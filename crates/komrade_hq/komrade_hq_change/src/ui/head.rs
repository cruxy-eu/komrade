//! The head of a change: its pull request, or its branch and what that is compared with.

use std::rc::Rc;

use gpui::{Div, FontWeight, IntoElement, SharedString, Stateful, div, prelude::*, px};
use gpui_component::tooltip::Tooltip;
use komrade_hq_shell::Clock;
use komrade_hq_theme::bits::icon_button;
use komrade_hq_theme::{Icon, Theme};
use komrade_review_diff::Layout;

use super::{Run, finishing, list};
use crate::files::DiffStyle;
use crate::list::StampsView;
use crate::options::FileTree;
use crate::state::ChangeCommand;
use crate::view::{About, ChangeHead, ChangeView, ChecksMark, Code};
use crate::words;

/// The height of the line that names a change.
const LINE: f32 = 19.;

/// The head of the change I am at, over the code, with the switch between one column and two while there is code.
pub(super) fn head(
    head: Option<&ChangeHead>,
    view: &ChangeView,
    stamps: &StampsView,
    clock: Clock,
    theme: &Theme,
    run: &Run,
) -> impl IntoElement + use<> {
    let layout = match view {
        ChangeView::Files(files) => match &files.code {
            Code::File(diff) => Some(diff.layout),
            Code::AllFiles(whole) => Some(whole.layout()),
            Code::NoFile => None,
        },
        _ => None,
    };
    div()
        .flex_none()
        .flex()
        .items_center()
        .justify_between()
        .gap(px(10.))
        .pt(px(16.))
        .pb(px(12.))
        .px(px(24.))
        .child(
            div()
                .min_w_0()
                .children(head.map(|head| named(head, clock, theme))),
        )
        .child(
            div()
                .flex()
                .flex_none()
                .items_center()
                .gap(px(16.))
                .children(list::button(stamps, theme, run))
                .children(layout.map(|_| finishing::button(theme, run)))
                .children(layout.map(|layout| other_layout(layout, theme, run))),
        )
}

/// What names a change: the number, the title and the checks of its pull request, with who opened it when I did not and
/// what it merges into when that is no default branch, or that it has none, its branch and what that is
/// compared with. In a workspace of several repositories its repository comes first, and when its files are the ones of
/// its checkout, the moment that they are as of comes last.
///
/// Where there is no room for all of it the moment goes first, then what a branch is compared with, and only then the
/// name is cut. The tooltip has the whole line.
pub(super) fn named(head: &ChangeHead, clock: Clock, theme: &Theme) -> Stateful<Div> {
    let quiet = |words: String| div().flex_none().text_color(theme.muted).child(words);
    let strong = |words: String| {
        div()
            .min_w_0()
            .truncate()
            .font_weight(FontWeight::SEMIBOLD)
            .child(words)
    };
    let moment = head.fetched_at.map(|at| clock.moment(at));
    let whole = SharedString::from(words::whole_line(head, moment.as_deref()));
    let as_of = moment.map(|moment| {
        quiet(words::as_of(&head.about, &moment)).debug_selector(|| "as-of".to_owned())
    });
    let against = match &head.about {
        About::NoPullRequest { base } => base
            .as_deref()
            .map(|base| quiet(words::compared_with(base)).debug_selector(|| "against".to_owned())),
        About::PullRequest { .. } | About::NotSaid => None,
    };
    let name = div()
        .flex()
        .min_w_0()
        .max_w_full()
        .h(px(LINE))
        .items_center()
        .gap(px(10.))
        .children(head.repository.clone().map(quiet));
    let name = match &head.about {
        About::PullRequest {
            number,
            title,
            draft,
            author,
            base,
            checks,
        } => name
            .child(quiet(words::reference(head.code.as_ref(), *number)))
            .child(strong(title.clone()))
            .children(words::by_whom_and_into(author.as_deref(), base.as_deref()).map(quiet))
            .children(draft.then(|| quiet(words::DRAFT.to_owned())))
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
        About::NotSaid => name.child(strong(head.change.branch.clone())),
        About::NoPullRequest { .. } => name
            .child(
                quiet(words::NO_PULL_REQUEST.to_owned())
                    .debug_selector(|| "no-pull-request".to_owned()),
            )
            .child(strong(head.change.branch.clone()).debug_selector(|| "the-branch".to_owned())),
    };
    // What has no room beside the name goes to a line below it, and nobody sees that one.
    let change = &head.change;
    div()
        .id(SharedString::from(format!(
            "named:{}:{}",
            change.repository, change.branch
        )))
        .flex()
        .flex_wrap()
        .content_start()
        .min_w_0()
        .h(px(LINE))
        .line_height(px(LINE))
        .overflow_hidden()
        .gap_x(px(10.))
        .debug_selector(|| "named".to_owned())
        .child(name)
        .children([against, as_of].into_iter().flatten())
        .tooltip(move |window, cx| Tooltip::new(whole.clone()).build(window, cx))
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
        .cursor_pointer()
        .text_color(theme.muted)
        .hover(|it| it.text_color(theme.text))
        .on_click(move |_, window, cx| run(ChangeCommand::LayOut { style }, window, cx))
        .child(label)
}

/// The button that hides the files at the side, or shows them again. It stands in a head that moves the window.
pub fn files_button(files: FileTree, theme: &Theme, run: &Run) -> Stateful<Div> {
    let says = match files {
        FileTree::Shown => "Hide the files  ⌥F",
        FileTree::Hidden => "Show the files  ⌥F",
    };
    let run = Rc::clone(run);
    icon_button("files-at-the-side", Icon::Files, says, theme)
        .on_click(move |_, window, cx| run(ChangeCommand::ToggleFileTree, window, cx))
}
