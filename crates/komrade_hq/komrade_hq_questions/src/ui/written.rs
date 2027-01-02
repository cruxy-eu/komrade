//! What an agent wrote, in Markdown, as a question shows it. Its code is a sketch, in no file, and a word over it says so.

use std::cell::Cell;
use std::rc::Rc;

use gpui::{Div, FontWeight, Hsla, div, prelude::*, px};
use komrade_hq_prose::ui::{self as prose, Drawn, Opens};
use komrade_hq_prose::{Block, Limits, What};
use komrade_hq_theme::Theme;
use komrade_questions_api::QuestionText;

use super::Run;
use crate::state::QuestionsCommand;
use crate::words;

/// How large the letters of what is asked are, and how high its lines.
const TITLE: f32 = 20.;
const TITLE_LINE: f32 = 27.;

/// What is between two blocks.
const GAP: f32 = 6.;

/// Reads a text with what is left for its question.
type Read = fn(&QuestionText, &mut Limits) -> Vec<Block>;

/// Draws the texts of one question, which share its limits: what is drawn first has most of them. Each has an `id` that no
/// other text of it has.
pub(super) struct Writes<'a> {
    pub(super) theme: &'a Theme,
    pub(super) run: &'a Run,
    opens: Opens,
    left: Cell<Limits>,
}

impl<'a> Writes<'a> {
    pub(super) fn new(theme: &'a Theme, run: &'a Run) -> Self {
        let asks = Rc::clone(run);
        let opens = move |page, window: &mut _, cx: &mut _| {
            asks(QuestionsCommand::OpenPage(page), window, cx);
        };
        Self {
            theme,
            run,
            opens: Rc::new(opens),
            left: Cell::new(Limits::default()),
        }
    }

    /// What is asked, in large letters. Code in it is as large as all code.
    pub(super) fn title(&self, id: &str, says: &QuestionText) -> Div {
        let look = self.look(self.theme.text, FontWeight::SEMIBOLD);
        let blocks = self.read(words::written_as_a_title, says);
        let blocks = blocks.iter().enumerate().map(|(at, it)| {
            let drawn = prose::block(&format!("{id}-{at}"), it, &look);
            match it.what {
                What::Code(_) => drawn,
                What::Text(_)
                | What::Heading(_)
                | What::Item { .. }
                | What::Columns(_)
                | What::Row(_)
                | What::Rule => drawn.text_size(px(TITLE)).line_height(px(TITLE_LINE)),
            }
        });
        under_each_other().children(blocks)
    }

    /// What `read` makes of `says` in `colour`, as large as what is around it.
    pub(super) fn text(&self, id: &str, read: Read, says: &QuestionText, colour: Hsla) -> Div {
        self.blocks(
            id,
            &self.read(read, says),
            &self.look(colour, FontWeight::NORMAL),
        )
    }

    /// The same, a little stronger.
    pub(super) fn strong(&self, id: &str, says: &QuestionText, colour: Hsla) -> Div {
        self.blocks(
            id,
            &self.read(words::written, says),
            &self.look(colour, FontWeight::MEDIUM),
        )
    }

    fn read(&self, read: Read, says: &QuestionText) -> Vec<Block> {
        let mut left = self.left.get();
        let blocks = read(says, &mut left);
        self.left.set(left);
        blocks
    }

    fn blocks(&self, id: &str, blocks: &[Block], look: &Drawn<'_>) -> Div {
        let blocks = blocks.iter().enumerate();
        let block = |(at, it)| prose::block(&format!("{id}-{at}"), it, look);
        under_each_other().children(blocks.map(block))
    }

    fn look(&self, colour: Hsla, weight: FontWeight) -> Drawn<'_> {
        Drawn {
            theme: self.theme,
            colour,
            weight,
            ground: self.theme.raised,
            over_code: Some(words::SKETCH),
            opens: &self.opens,
        }
    }
}

fn under_each_other() -> Div {
    div().min_w_0().flex().flex_col().gap(px(GAP))
}
