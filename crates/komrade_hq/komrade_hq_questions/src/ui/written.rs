//! What an agent wrote, in Markdown, as a question shows it. Its code is a sketch, in no file, and a word over it says so.

use std::rc::Rc;

use gpui::{Div, FontWeight, Hsla, div, prelude::*, px};
use komrade_hq_prose::ui::{self as prose, Drawn, Opens};
use komrade_hq_prose::{Block, What};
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

/// Draws the texts of one question. Each has an `id` that no other text of it has.
pub(super) struct Writes<'a> {
    theme: &'a Theme,
    opens: Opens,
}

impl<'a> Writes<'a> {
    pub(super) fn new(theme: &'a Theme, run: &Run) -> Self {
        let run = Rc::clone(run);
        let opens = move |page, window: &mut _, cx: &mut _| {
            run(QuestionsCommand::OpenPage(page), window, cx);
        };
        Self {
            theme,
            opens: Rc::new(opens),
        }
    }

    /// What is asked, in large letters. Code in it is as large as all code.
    pub(super) fn title(&self, id: &str, says: &QuestionText) -> Div {
        let look = self.look(self.theme.text, FontWeight::SEMIBOLD);
        let blocks = words::written_as_a_title(says);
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

    /// `blocks` in `colour`, as large as what is around them.
    pub(super) fn text(&self, id: &str, blocks: &[Block], colour: Hsla) -> Div {
        self.blocks(id, blocks, &self.look(colour, FontWeight::NORMAL))
    }

    /// The same, a little stronger.
    pub(super) fn strong(&self, id: &str, blocks: &[Block], colour: Hsla) -> Div {
        self.blocks(id, blocks, &self.look(colour, FontWeight::MEDIUM))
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
