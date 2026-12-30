//! What is about to leave, for wherever I am: what I said, to which question, and "Undo".

use std::rc::Rc;

use chrono::FixedOffset;
use gpui::{
    AnyElement, App, AvailableSpace, Bounds, Div, Pixels, Stateful, Window, canvas, div, point,
    prelude::*, px, size,
};
use komrade_hq_shell::Timestamp;
use komrade_hq_theme::Theme;
use komrade_hq_theme::bits::once;

use super::Run;
use crate::answers::{AnswerIs, Holds};
use crate::state::{Leaves, QuestionsCommand};
use crate::words;

/// How wide it is at most, so that "Undo" is not far from what it takes back.
const WIDEST: f32 = 800.;

/// What it has at least of a bar that has other things: the time and "Undo".
const NARROWEST: f32 = 150.;

const UNDO: &str = "Undo";

/// Between two things of it.
const GAP: f32 = 12.;

/// The question is there while it has so much, or all that it needs. Of less nobody can read a word.
const READABLE: f32 = 90.;

/// More than the bar has is taken from how it stands only once nothing of what I said is left.
const ANSWER_GIVES: f32 = 1e9;

/// What there is of the line, from all of it to the least. The first that has room is drawn. What the bar has next to it
/// gives way after the last one, and what I said after that.
const FORMS: [Form; 4] = [
    Form(Question::IsThere, Stands::InFull, Others::AreThere),
    Form(Question::IsNotThere, Stands::InFull, Others::AreThere),
    Form(Question::IsNotThere, Stands::InShort, Others::AreThere),
    THE_LEAST,
];

const THE_LEAST: Form = Form(Question::IsNotThere, Stands::InShort, Others::AreNotThere);

#[derive(Clone, Copy)]
struct Form(Question, Stands, Others);

/// What a bar has between its left and its right: what is about to leave, in the middle.
pub(super) fn between(
    leaves: Option<&Leaves>,
    now: Timestamp,
    zone: FixedOffset,
    theme: &Theme,
    run: &Run,
) -> Div {
    leaves.map_or_else(
        || div().flex_1(),
        |it| self::leaves(it, now, zone, theme, run),
    )
}

/// It takes the free room of the bar that it stands in. It asks for [`THE_LEAST`], and the rest of it has only what nobody
/// else needs: so nothing in the bar moves for that.
pub fn leaves(leaves: &Leaves, now: Timestamp, zone: FixedOffset, theme: &Theme, run: &Run) -> Div {
    let line = Line {
        leaves: leaves.clone(),
        now,
        zone,
        theme: theme.clone(),
        run: Rc::clone(run),
    };
    let asks_for = line.drawn(THE_LEAST, Drawn::ToMeasure);
    let drawn = canvas(
        move |bounds, window, cx| line.placed(bounds, window, cx),
        |_, mut line, window, cx| line.paint(window, cx),
    );
    div()
        .relative()
        .flex_grow(1.)
        .flex_shrink(1.)
        .min_w(px(NARROWEST))
        .flex()
        .items_center()
        // The layout rounds, and a line that has a part of a point too little is cut.
        .child(asks_for.pr(px(1.)).invisible())
        .child(drawn.absolute().inset_0())
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Question {
    IsThere,
    IsNotThere,
}

#[derive(Clone, Copy)]
enum Stands {
    InFull,
    InShort,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Others {
    AreThere,
    AreNotThere,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Drawn {
    /// It is not seen and not clicked, and says how much room it needs.
    ToMeasure,
    ToSee,
}

struct Line {
    leaves: Leaves,
    now: Timestamp,
    zone: FixedOffset,
    theme: Theme,
    run: Run,
}

impl Line {
    /// The line in the middle of `bounds`, with as much of it as has room there.
    fn placed(&self, bounds: Bounds<Pixels>, window: &mut Window, cx: &mut App) -> AnyElement {
        let mut needs = |form| {
            let mut line = self.drawn(form, Drawn::ToMeasure).into_any_element();
            let any = size(AvailableSpace::MaxContent, AvailableSpace::MaxContent);
            line.layout_as_root(any, window, cx).width
        };
        let all = FORMS.map(|it| (it, needs(it)));
        let room = bounds.size.width.min(px(WIDEST));
        let [whole, without, ..] = all;
        let is_readable = without.1 + px(GAP + READABLE) <= room;
        let (form, needs) = match is_readable {
            true => whole,
            false => {
                let fits = all.into_iter().find(|(_, needs)| *needs <= room);
                fits.unwrap_or((THE_LEAST, room))
            }
        };
        let width = needs.min(room);
        let before = (bounds.size.width - width) / 2.;
        let line = self.drawn(form, Drawn::ToSee);
        let mut line = line.w(width).h(bounds.size.height).into_any_element();
        let has = size(
            AvailableSpace::Definite(width),
            AvailableSpace::Definite(bounds.size.height),
        );
        line.prepaint_as_root(bounds.origin + point(before, px(0.)), has, window, cx);
        line
    }

    fn drawn(&self, Form(question, stands, others): Form, drawn: Drawn) -> Div {
        let gives_way = |by: f32, says: String, name: &'static str| {
            let part = div().min_w_0().flex_shrink(by).truncate().child(says);
            part.when(drawn == Drawn::ToSee, |it| {
                it.debug_selector(|| name.to_owned())
            })
        };
        let leaves = &self.leaves;
        let in_words = match stands {
            Stands::InFull => words::how_mine_stands,
            Stands::InShort => words::how_mine_stands_in_short,
        };
        let stands = in_words(&leaves.mine.is, self.now, self.zone);
        let stands = match &leaves.mine.is {
            AnswerIs::Held(Holds::Until(_)) => {
                let until = div().flex_none().child(stands);
                until.when(drawn == Drawn::ToSee, |it| {
                    it.debug_selector(|| "when it leaves".to_owned())
                })
            }
            _ => gives_way(1., stands, "why it stays"),
        };
        let asks = (question == Question::IsThere).then(|| {
            let asks = words::asks(&leaves.question);
            gives_way(ANSWER_GIVES * ANSWER_GIVES, asks, "what it answers")
        });
        let others = words::and_others(leaves).filter(|_| others == Others::AreThere);
        div()
            .min_w_0()
            .flex()
            .items_center()
            .gap(px(GAP))
            .text_size(px(12.5))
            .text_color(self.theme.muted)
            .child(
                gives_way(ANSWER_GIVES, words::leaves(leaves), "what i said")
                    .text_color(self.theme.green),
            )
            .children(asks)
            .child(stands)
            .children(others.map(|it| div().flex_none().child(it)))
            .child(match drawn {
                Drawn::ToMeasure => div().flex_none().child(UNDO).into_any_element(),
                Drawn::ToSee => self.undo().into_any_element(),
            })
    }

    fn undo(&self) -> Stateful<Div> {
        let id = self.leaves.question.id.clone();
        let run = Rc::clone(&self.run);
        let bright = self.theme.text;
        div()
            .id("undo-what-leaves")
            .debug_selector(|| "undo what leaves".to_owned())
            // The bar is what moves the window.
            .occlude()
            .flex_none()
            .text_color(self.theme.text_2)
            .cursor_pointer()
            .hover(move |style| style.text_color(bright))
            .on_click(once(move |window, cx| {
                run(QuestionsCommand::TakeBack(id.clone()), window, cx);
            }))
            .child(UNDO)
    }
}
