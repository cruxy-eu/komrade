//! What the selected row changes: its files beside the diff of the file I am at, or why there is none to show.

use gpui::{Context, IntoElement, div, prelude::*};
use komrade_hq_state::{ChangeView, View};

use super::bits::nothing;
use super::{diff, files};
use crate::code::Painted;
use crate::theme::Theme;
use crate::window::HqWindow;
use crate::words;

pub(crate) fn change(
    window: &HqWindow,
    view: &View,
    painted: Option<&Painted>,
    theme: &Theme,
    cx: &mut Context<HqWindow>,
) -> impl IntoElement {
    let part = div().flex_1().min_h_0().flex();
    match &view.change {
        ChangeView::Files(changed) => {
            part.child(files::files(window, changed, theme, cx))
                .child(diff::diff(
                    window,
                    changed.diff.as_ref(),
                    painted,
                    theme,
                    cx,
                ))
        }
        other => {
            let (line, under) = words::no_files(other).unwrap_or_default();
            part.child(nothing(line, under, theme))
        }
    }
}
