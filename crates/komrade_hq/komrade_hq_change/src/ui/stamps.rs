//! What I wrote on the code, as it is drawn: the mark under a part of a line, the bar and the letter of a stamp on lines, the
//! word at the end of its first line, the frame of the marked line, and the field for my own words.

use std::ops::Range;
use std::rc::Rc;

use gpui::{
    AnyElement, App, Bounds, Div, Entity, HighlightStyle, Hsla, MouseButton, Pixels, Point,
    SharedString, UnderlineStyle, UniformListDecoration, Window, div, prelude::*, px,
};
use gpui_component::input::{Textarea, TextareaState};
use komrade_hq_shell::{ChangeRef, FilePath};
use komrade_hq_theme::Theme;

use super::Run;
use super::answer;
use super::code::PaintedCell;
use super::diff::Drawing;
use super::ring;
use crate::gap::DrawnRows;
use crate::selection::{self, Side};
pub(super) use crate::stamps::asks;
use crate::stamps::{Asks, Covers, OnLine, StampView, Strength, at_the_numbers, on_line};
use crate::state::{ChangeCommand, RingOn};
use crate::view::WordsField;
use crate::words;

/// The bar of a stamp on lines: how far it is from the edge, which a line that is new since my last look has, and how wide.
/// There is room on both sides of it, or it looks as one with that edge, or with the number.
pub(super) const BAR_LEFT: f32 = 4.;
pub(super) const BAR_WIDTH: f32 = 3.;

/// How thick the mark under a part of a line is.
const UNDER_A_PART: f32 = 2.;

/// How much of a stamp is seen once it went.
const FAINT: f32 = 0.45;

/// How much a line says of the part that a stamp is on, and of my words, in characters.
const LONGEST_PART: usize = 40;
const LONGEST_WORDS: usize = 120;

/// The field for my words: its width, how high it is with one line of them, and how far it is from the code it is about.
const FIELD_WIDTH: f32 = 440.;
const FIELD_HEIGHT: f32 = 64.;
const FIELD_AWAY: f32 = 6.;

/// How far a field of `gpui_component` has its text from its edge.
const TEXT_IN_A_FIELD: f32 = 10.;

/// The stamps on one file.
pub(super) struct OnFile<'a>(Vec<&'a StampView>);

impl<'a> OnFile<'a> {
    /// Those of `stamps` on the file at `path` of `change`.
    pub(super) fn of(stamps: &'a [StampView], change: Option<&ChangeRef>, path: &FilePath) -> Self {
        let is_on_it = |it: &&StampView| Some(&it.change) == change && it.path == *path;
        Self(stamps.iter().filter(is_on_it).collect())
    }

    /// The ones on the line of `cell`, on `side` of the file.
    pub(super) fn on(&self, cell: &PaintedCell, side: Side) -> Vec<OnLine<'a>> {
        if self.0.is_empty() {
            return Vec::new();
        }
        let length = cell.text.chars().count();
        on_line(self.0.iter().copied(), side, cell.number, length)
    }

    /// The ones on a row of one column that shows `old` and `new`, each once.
    pub(super) fn on_both(
        &self,
        old: Option<&PaintedCell>,
        new: Option<&PaintedCell>,
    ) -> Vec<OnLine<'a>> {
        let mut found = old.map_or_else(Vec::new, |cell| self.on(cell, Side::Old));
        for it in new.map_or_else(Vec::new, |cell| self.on(cell, Side::New)) {
            match found
                .iter_mut()
                .find(|other| other.stamp.number == it.stamp.number)
            {
                Some(other) => other.is_first |= it.is_first,
                None => found.push(it),
            }
        }
        found
    }
}

/// The colour that says what something `asks` for.
pub(super) fn colour_of(asks: Asks, theme: &Theme) -> Hsla {
    match asks {
        Asks::Change => theme.orange,
        Asks::Answer => theme.blue,
        Asks::Nothing => theme.green,
        Asks::MyWords => theme.accent,
    }
}

/// The colour of `stamp`, as strong as that is.
fn colour(stamp: &StampView, theme: &Theme) -> Hsla {
    let colour = colour_of(stamp.asks(), theme);
    match stamp.strength {
        Strength::Full => colour,
        Strength::Faint => colour.opacity(FAINT),
    }
}

/// The marks under the parts of `text` that `stamps` are on.
pub(super) fn under_the_parts(
    stamps: &[OnLine<'_>],
    text: &str,
    theme: &Theme,
) -> Vec<(Range<usize>, HighlightStyle)> {
    let marks = stamps.iter().filter_map(|it| match &it.covers {
        Covers::TheLine => None,
        Covers::Part(columns) => {
            let style = HighlightStyle {
                underline: Some(UnderlineStyle {
                    thickness: px(UNDER_A_PART),
                    color: Some(colour(it.stamp, theme)),
                    wavy: false,
                }),
                ..HighlightStyle::default()
            };
            Some((selection::bytes(text, columns.clone()), style))
        }
    });
    marks.filter(|(bytes, _)| !bytes.is_empty()).collect()
}

/// The bar at the numbers of a line that is whole in one of `stamps`.
pub(super) fn bar(stamps: &[OnLine<'_>], theme: &Theme) -> Option<Div> {
    let on_the_line = at_the_numbers(stamps)?;
    let bar = div()
        .absolute()
        .left(px(BAR_LEFT))
        .top_0()
        .bottom_0()
        .w(px(BAR_WIDTH));
    Some(bar.bg(colour(on_the_line.stamp, theme)))
}

/// The letter in a square of the stamp of `stamps` whose first line this is, where a number would be. A click chooses it.
pub(super) fn letter(stamps: &[OnLine<'_>], drawing: &Drawing, run: &Run) -> Option<AnyElement> {
    let it = at_the_numbers(stamps.iter().filter(|it| it.is_first))?;
    let (letter, _) = words::stamp(it.stamp);
    let size = drawing.line * 0.8;
    let square = div()
        .size(size)
        .flex_none()
        .flex()
        .items_center()
        .justify_center()
        .rounded(px(3.))
        .bg(colour(it.stamp, &drawing.theme))
        .text_color(drawing.theme.bg)
        .text_size(size * 0.7)
        .line_height(size)
        .child(letter);
    Some(chooses(square, "letter", it.stamp, drawing, run).into_any_element())
}

/// What stands at the end of a line that is the first one of `stamps`: the word of each, the part of `text` it is on and my
/// words. A click on it chooses the stamp.
pub(super) fn said(stamps: &[OnLine<'_>], text: &str, drawing: &Drawing, run: &Run) -> Vec<Div> {
    let theme = &drawing.theme;
    let open = drawing.open.as_ref().map(|it| &*it.answer);
    let first = stamps.iter().filter(|it| it.is_first);
    let said = first.map(|it| {
        let (_, word) = words::stamp(it.stamp);
        let part = match &it.covers {
            Covers::TheLine => None,
            Covers::Part(columns) => Some(cut(
                &text[selection::bytes(text, columns.clone())],
                LONGEST_PART,
            )),
        };
        let mine = it.stamp.words.as_ref();
        let mine = mine.map(|words| cut(words.as_str(), LONGEST_WORDS));
        let quiet = match it.stamp.strength {
            Strength::Full => 1.,
            Strength::Faint => FAINT,
        };
        let said = div()
            .ml(px(16.))
            .flex_none()
            .flex()
            .gap(px(6.))
            .font_family(theme.sans.clone())
            .text_size(theme.small_size)
            .children((!word.is_empty()).then(|| {
                let named = div().flex_none().text_color(colour(it.stamp, theme));
                named.child(word)
            }))
            .children(part.map(|part| {
                let part = div()
                    .flex_none()
                    .font_family(theme.mono.clone())
                    .child(part);
                part.text_color(theme.muted.opacity(quiet))
            }))
            .children(mine.map(|mine| {
                // Where there is no room for all of them, they are cut.
                let mine = div().min_w_0().truncate().child(mine);
                mine.text_color(theme.text.opacity(quiet))
            }))
            .children(answer::word(it.stamp, open, theme, run));
        chooses(said, "word", it.stamp, drawing, run)
    });
    said.collect()
}

/// `text` in one line, with its first `longest` characters.
pub(super) fn cut(text: &str, longest: usize) -> SharedString {
    let line = text.split_whitespace().collect::<Vec<_>>().join(" ");
    match line.char_indices().nth(longest) {
        Some((end, _)) => format!("{}…", &line[..end]).into(),
        None => line.into(),
    }
}

/// `this`, a `part` of what is drawn of `stamp`: a press on it chooses the stamp, and does nothing to the line behind it.
/// The right button opens the ring there too.
fn chooses(this: Div, part: &'static str, stamp: &StampView, drawing: &Drawing, run: &Run) -> Div {
    let of_the_stamp = RingOn::Stamp {
        change: stamp.change.clone(),
        number: stamp.number,
    };
    let opens = ring::opens(&drawing.mouse, &drawing.theme, run, move |_| {
        of_the_stamp.clone()
    });
    let run = Rc::clone(run);
    let (change, number) = (stamp.change.clone(), stamp.number);
    this.debug_selector(move || format!("{part}:{number}"))
        .cursor_pointer()
        .on_mouse_down(MouseButton::Right, opens)
        .on_mouse_down(MouseButton::Left, move |event, window, cx| {
            cx.stop_propagation();
            if event.first_mouse {
                return;
            }
            let change = change.clone();
            run(ChangeCommand::ChooseStamp { change, number }, window, cx);
        })
}

/// The thin frame of the marked line, when `drawing` marks the row `row` on `side`.
pub(super) fn frame(row: usize, side: Side, drawing: &Drawing) -> Option<Div> {
    let mark = drawing.selection.filter(|it| it.is_empty())?;
    let is_here = mark.rows().contains(&row) && mark.side() == side;
    is_here.then(|| {
        div()
            .debug_selector(|| "marked".to_owned())
            .absolute()
            .inset_0()
            .border_1()
            .border_color(drawing.theme.accent)
    })
}

/// The field for my own words, next to the rows it is about: under them, and over them when there is no room.
pub(super) struct NextToTheCode {
    pub(super) words: WordsField,
    pub(super) field: Entity<TextareaState>,
    pub(super) theme: Theme,
    /// The rows as they are drawn.
    pub(super) drawn: DrawnRows,
}

impl UniformListDecoration for NextToTheCode {
    fn compute(
        &self,
        _: Range<usize>,
        bounds: Bounds<Pixels>,
        scroll_offset: Point<Pixels>,
        line: Pixels,
        _: usize,
        _: &mut Window,
        _: &mut App,
    ) -> AnyElement {
        let theme = &self.theme;
        let under = line * self.drawn.place_of(self.words.rows.end) as f32 + px(FIELD_AWAY);
        let over = line * self.drawn.place_of(self.words.rows.start) as f32 - px(FIELD_AWAY);
        let top = -scroll_offset.y;
        let fits_under = under + px(FIELD_HEIGHT) <= top + bounds.size.height;
        let fits_over = over - px(FIELD_HEIGHT) >= top;
        let left = match self.words.side {
            Side::New => bounds.size.width / 2.,
            Side::Old | Side::Unified => px(0.),
        };
        let field = div()
            .debug_selector(|| "my-words".to_owned())
            .occlude()
            .w(px(FIELD_WIDTH).min(bounds.size.width - left - px(48.)))
            .p(px(8.))
            .rounded(px(8.))
            .border_1()
            .border_color(theme.accent)
            .bg(theme.overlay)
            .shadow_lg()
            .font_family(theme.sans.clone())
            .text_size(theme.text_size)
            .text_color(theme.text)
            .child(Textarea::new(&self.field).appearance(false).bordered(false))
            .child(
                div()
                    .px(px(TEXT_IN_A_FIELD))
                    .text_size(theme.small_size)
                    .text_color(theme.muted)
                    .child(words::KEEPS_AND_LEAVES),
            );
        // The rows are scrolled, and this with them.
        let place = div()
            .w(bounds.size.width)
            .pl(left + px(40.))
            .flex()
            .flex_col();
        match fits_under || !fits_over {
            true => place.pt(under).child(field),
            false => place.h(over).justify_end().child(field),
        }
        .into_any_element()
    }
}
