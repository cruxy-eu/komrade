//! Where the files and the diff of the selected row come. Nothing reads a diff yet, and the part says so.

use gpui::{IntoElement, div, prelude::*};

use super::bits::nothing;
use crate::theme::Theme;

pub(crate) fn work(selected: bool, theme: &Theme) -> impl IntoElement {
    let said = if selected {
        nothing(
            "No diff yet",
            "The files and the diff of a change come with a later step.",
            theme,
        )
    } else {
        nothing("Nothing selected", "J and K move through the inbox.", theme)
    };
    div().flex_1().min_h_0().flex().child(said)
}
