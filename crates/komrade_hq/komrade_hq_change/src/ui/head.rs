//! The head of a change: its pull request, or its branch and what that is compared with.

use std::rc::Rc;

use gpui::{Div, FontWeight, IntoElement, Stateful, div, prelude::*, px};
use gpui_component::tooltip::Tooltip;
use komrade_hq_theme::{Icon, Theme};
use komrade_review_diff::Layout;

use super::Run;
use crate::files::DiffStyle;
use crate::options::FileTree;
use crate::state::ChangeCommand;
use crate::view::{About, ChangeHead, ChangeView, ChecksMark, Code};
use crate::words;

/// The height of the head of the change I am at, and of the files at the side: they stand next to each other.
pub(super) const HEIGHT: f32 = 46.;

/// The head of the change I am at, over the code, with the switch between one column and two while there is code, and
/// the button that brings the files back while they are hidden.
pub(super) fn head(
    head: Option<&ChangeHead>,
    view: &ChangeView,
    files: FileTree,
    theme: &Theme,
    run: &Run,
) -> impl IntoElement + use<> {
    let layout = match view {
        ChangeView::Files(files) => match &files.code {
            Code::File(diff) => Some(diff.layout),
            Code::Whole(whole) => Some(whole.layout()),
            Code::NoFile => None,
        },
        _ => None,
    };
    div()
        .h(px(HEIGHT))
        .flex_none()
        .flex()
        .items_center()
        .justify_between()
        .gap(px(10.))
        .pl(px(16.))
        .pr(px(10.))
        .child(
            div()
                .min_w_0()
                .children(head.map(|head| named(head, theme))),
        )
        .child(
            div()
                .flex()
                .flex_none()
                .items_center()
                .gap(px(6.))
                .children(layout.map(|layout| other_layout(layout, theme, run)))
                .children((files == FileTree::Hidden).then(|| files_button(files, theme, run))),
        )
}

/// What names a change: the number, the title and the checks of its pull request, with who opened it when I did not and
/// what it merges into when that is no default branch, or its branch and what that is
/// compared with. In a workspace of several repositories its repository comes first.
pub(super) fn named(head: &ChangeHead, theme: &Theme) -> Div {
    let quiet = |words: String| div().flex_none().text_color(theme.muted).child(words);
    let strong = |words: String| {
        div()
            .min_w_0()
            .truncate()
            .font_weight(FontWeight::SEMIBOLD)
            .child(words)
    };
    let row = div()
        .flex()
        .min_w_0()
        .items_center()
        .gap(px(10.))
        .children(head.repository.clone().map(quiet));
    match &head.about {
        About::PullRequest {
            number,
            title,
            draft,
            author,
            base,
            checks,
        } => row
            .child(quiet(words::reference(head.code.as_ref(), *number)))
            .child(strong(title.clone()))
            .children(words::by_whom_and_into(author.as_deref(), base.as_deref()).map(quiet))
            .children(draft.then(|| quiet("draft".to_owned())))
            .children(checks.map(|checks| {
                let (icon, colour) = match checks {
                    ChecksMark::Passed => (Icon::Check, theme.green),
                    ChecksMark::Running => (Icon::Running, theme.orange),
                    ChecksMark::Failed => (Icon::Failed, theme.red),
                };
                div()
                    .flex()
                    .flex_none()
                    .items_center()
                    .gap(px(6.))
                    .child(icon.in_colour(colour))
                    .child(quiet(words::checks(checks).to_owned()))
            })),
        about @ (About::NotSaid | About::NoPullRequest { .. }) => row
            .child(strong(head.change.branch.clone()))
            .children(words::compared(about).map(quiet)),
    }
}

/// The switch between one column and two: it says the one that a click goes to.
fn other_layout(layout: Layout, theme: &Theme, run: &Run) -> Stateful<Div> {
    let (label, style) = match layout {
        Layout::Unified => ("Split", DiffStyle::Split),
        Layout::Split => ("Unified", DiffStyle::Unified),
    };
    let run = Rc::clone(run);
    div()
        .id("lay-out")
        .flex_none()
        .px(px(6.))
        .py(px(4.))
        .cursor_pointer()
        .text_color(theme.muted)
        .hover(|it| it.text_color(theme.text))
        .on_click(move |_, window, cx| run(ChangeCommand::LayOut { style }, window, cx))
        .child(label)
}

/// The button that hides the files at the side, or shows them again.
pub(super) fn files_button(files: FileTree, theme: &Theme, run: &Run) -> Stateful<Div> {
    let says = match files {
        FileTree::Shown => "Hide the files  ⌥F",
        FileTree::Hidden => "Show the files  ⌥F",
    };
    let run = Rc::clone(run);
    div()
        .id("files-at-the-side")
        .flex()
        .flex_none()
        .size(px(28.))
        .items_center()
        .justify_center()
        .rounded(px(7.))
        .cursor_pointer()
        .hover(|it| it.bg(theme.raised))
        .tooltip(move |window, cx| Tooltip::new(says).build(window, cx))
        .on_click(move |_, window, cx| run(ChangeCommand::ToggleFileTree, window, cx))
        .child(Icon::Files.in_colour(theme.muted))
}
