//! The files at the side, under their folders, nested: every file or only the ones that changed, each of those with a
//! mark that says how.

use std::rc::Rc;

use gpui::{
    AnyElement, Div, IntoElement, SharedString, Stateful, UniformListScrollHandle, div, prelude::*,
    px, uniform_list,
};
use gpui_component::tooltip::Tooltip;
use komrade_hq_theme::bits::HEAD_HEIGHT;
use komrade_hq_theme::{Icon, Theme};
use komrade_review_diff::FileStatus;

use super::{Run, head};
use crate::list::StampsView;
use crate::options::FileTree;
use crate::side::{ChangedView, Listing, SideView};
use crate::since::{MarksView, Shows};
use crate::state::ChangeCommand;
use crate::tree::{FolderView, TreeRow, UnchangedFile};
use crate::view::{FileView, Fold};
use crate::words;

/// The width of the files of the page.
pub const WIDTH: f32 = 276.;

/// The height of a row of the page.
const ROW: f32 = 28.;

/// How far a folder at the root stands in, and how much further a row does for each folder that holds it.
const PADDING: f32 = 8.;
const IN_FOLDER: f32 = 15.;

/// How far the icon of a file stands behind the chevron of a folder that is as deep.
const PAST_THE_CHEVRON: f32 = 19.;

/// The files that `side` lists, under what can be listed.
pub(super) fn files(
    scroll: &UniformListScrollHandle,
    side: &SideView,
    stamps: &Rc<StampsView>,
    width: f32,
    theme: &Theme,
    run: &Run,
) -> impl IntoElement + use<> {
    let head = div()
        .h(px(HEAD_HEIGHT))
        .flex()
        .flex_none()
        .items_center()
        .gap(px(14.))
        .pl(px(18.))
        .pr(px(10.))
        .children(
            side.lists
                .iter()
                .map(|listing| list_button(*listing, side, theme, run)),
        )
        .child(sum(side.changed, theme))
        .child(
            div()
                .flex_none()
                .child(head::files_button(FileTree::Shown, theme, run)),
        );
    let marks = side.marks.as_ref();
    let marks = marks.filter(|_| side.listing == Listing::Changed);
    let note = |words: String| {
        div()
            .flex_none()
            .px(px(18.))
            .py(px(8.))
            .text_size(theme.small_size)
            .child(words)
    };
    let since_my_look = marks.and_then(words::marks_note).map(|words| {
        let note = note(words).pt(px(0.)).text_color(theme.muted);
        note.debug_selector(|| "since-my-last-look".to_owned())
    });
    div()
        .w(px(width))
        .flex_none()
        .flex()
        .flex_col()
        .border_l_1()
        .border_color(theme.line)
        .bg(theme.panel)
        .child(head)
        .children(marks.map(|marks| how_i_stand(marks, theme, run)))
        .children(since_my_look)
        .child(tree(scroll, side, stamps, theme, run))
        .children(
            side.note
                .as_ref()
                .map(|why| note(words::side_note(why)).text_color(theme.faint)),
        )
}

/// How many of the files I viewed, and the switch between the new ones and all, when some are told apart as new.
fn how_i_stand(marks: &MarksView, theme: &Theme, run: &Run) -> Div {
    let switch = marks.new.map(|_| {
        div()
            .flex()
            .flex_none()
            .ml_auto()
            .rounded(px(6.))
            .border_1()
            .border_color(theme.line)
            .overflow_hidden()
            .children([Shows::New, Shows::All].map(|it| shows_button(it, marks, theme, run)))
    });
    div()
        .h(px(ROW))
        .flex()
        .flex_none()
        .items_center()
        .pl(px(18.))
        .pr(px(10.))
        .mb(px(4.))
        .text_size(theme.small_size)
        .text_color(theme.muted)
        .child(words::viewed(marks))
        .children(switch)
}

fn shows_button(shows: Shows, marks: &MarksView, theme: &Theme, run: &Run) -> Stateful<Div> {
    let run = Rc::clone(run);
    let words = words::shows(shows);
    let button = div()
        .id(words)
        .debug_selector(move || format!("shows:{words}"))
        .px(px(9.))
        .py(px(2.))
        .child(words);
    if marks.shows == shows {
        return button.bg(theme.select).text_color(theme.text);
    }
    button
        .cursor_pointer()
        .hover(|it| it.text_color(theme.text))
        .on_click(move |_, window, cx| run(ChangeCommand::Show { shows }, window, cx))
}

/// The button that lists `listing`, with how many files changed at the one that lists those.
fn list_button(listing: Listing, side: &SideView, theme: &Theme, run: &Run) -> Stateful<Div> {
    let count = side.changed.filter(|_| listing == Listing::Changed);
    let count = count.map(|changed| {
        div()
            .text_size(theme.small_size)
            .text_color(theme.faint)
            .child(changed.files.to_string())
    });
    let run = Rc::clone(run);
    let words = words::listing(listing);
    let button = div()
        .id(words)
        .flex()
        .flex_none()
        .items_center()
        .gap(px(4.))
        .child(words)
        .children(count);
    if side.listing == listing {
        return button.text_color(theme.text);
    }
    button
        .text_color(theme.muted)
        .cursor_pointer()
        .hover(|it| it.text_color(theme.text))
        .on_click(move |_, window, cx| run(ChangeCommand::List { listing }, window, cx))
}

/// The lines that the whole change gains and loses, or nothing where there is no room for both: they go to a line that is
/// out of sight then, because half of a number reads as another one.
fn sum(changed: Option<ChangedView>, theme: &Theme) -> Div {
    const LINE: f32 = 16.;
    // Only what comes after something on a line goes to the next one.
    let first = || div().w(px(0.)).h(px(LINE));
    div()
        .flex_1()
        .min_w_0()
        .h(px(LINE))
        .line_height(px(LINE))
        .overflow_hidden()
        .flex()
        .flex_wrap()
        .child(first())
        .children(changed.map(|it| lines(it.added, it.removed, theme)))
}

/// The rows of the tree that are in sight. Only the ones on the screen are drawn, and every row is as high as every
/// other.
fn tree(
    scroll: &UniformListScrollHandle,
    side: &SideView,
    stamps: &Rc<StampsView>,
    theme: &Theme,
    run: &Run,
) -> impl IntoElement + use<> {
    let tree = side.tree.clone();
    let at = side.at.and_then(|at| tree.sight_of(at));
    let drawn_in = Rc::new(theme.clone());
    let run = Rc::clone(run);
    let stamps = Rc::clone(stamps);
    uniform_list("files", tree.shown.len(), move |range, _, _| {
        range
            .filter_map(|sight| {
                let (row, fold) = tree.in_sight(sight)?;
                let selection = if at == Some(sight) {
                    Selection::At
                } else {
                    Selection::Elsewhere
                };
                Some(match row {
                    TreeRow::Folder(folder) => {
                        self::folder(folder, fold, selection, &drawn_in, &run).into_any_element()
                    }
                    TreeRow::File(file) => {
                        self::file(file, stamps.not_sent_in(file), selection, &drawn_in, &run)
                            .into_any_element()
                    }
                    TreeRow::Unchanged(file) => {
                        unchanged(file, selection, &drawn_in, &run).into_any_element()
                    }
                })
            })
            .collect::<Vec<AnyElement>>()
    })
    .track_scroll(scroll)
    .flex_1()
    .min_h_0()
    .px(px(8.))
    .pb(px(8.))
}

/// Whether a row of the tree is the one I am at: the file, or the collapsed folder that holds it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Selection {
    At,
    Elsewhere,
}

/// The lines a file or a change gains and loses: `+86 −12`. A side with no line is left out.
pub(super) fn lines(added: u32, removed: u32, theme: &Theme) -> Div {
    let some = |lines: u32| (lines > 0).then_some(lines);
    counts(some(added), some(removed), theme)
}

/// The same with both sides, also one with no line: `+5 −0`.
pub(super) fn lines_of_both_sides(added: u32, removed: u32, theme: &Theme) -> Div {
    counts(Some(added), Some(removed), theme)
}

fn counts(added: Option<u32>, removed: Option<u32>, theme: &Theme) -> Div {
    div()
        .flex()
        .flex_none()
        .gap(px(6.))
        .font_family(theme.mono.clone())
        .text_size(px(11.))
        .children(added.map(|lines| div().text_color(theme.green).child(words::added(lines))))
        .children(removed.map(|lines| div().text_color(theme.red).child(words::removed(lines))))
}

/// A row that stands in `behind` from the start of a folder that is as deep as it is.
fn entry(depth: usize, behind: f32, selection: Selection, theme: &Theme) -> Div {
    let depth = u16::try_from(depth).unwrap_or(u16::MAX);
    div()
        .h(px(ROW))
        .w_full()
        .flex()
        .flex_none()
        .items_center()
        .gap(px(7.))
        .pl(px(PADDING + behind + IN_FOLDER * f32::from(depth)))
        .pr(px(10.))
        .rounded(px(6.))
        .whitespace_nowrap()
        .cursor_pointer()
        .map(|this| match selection {
            Selection::At => this.bg(theme.select),
            Selection::Elsewhere => this.hover(|style| style.bg(theme.hover)),
        })
}

fn folder(
    folder: &FolderView,
    fold: Fold,
    selection: Selection,
    theme: &Theme,
    run: &Run,
) -> Stateful<Div> {
    let path = folder.path.clone();
    let chevron = match fold {
        Fold::Expanded => Icon::ChevronDown,
        Fold::Collapsed => Icon::Chevron,
    };
    entry(folder.depth, 0., selection, theme)
        .id(SharedString::from(format!("folder:{}", folder.path)))
        .text_color(match selection {
            Selection::At => theme.text,
            Selection::Elsewhere => theme.text_2,
        })
        .on_click({
            let run = Rc::clone(run);
            move |_, window, cx| {
                run(
                    ChangeCommand::ToggleFolder { path: path.clone() },
                    window,
                    cx,
                )
            }
        })
        .child(chevron.in_colour(theme.faint).size(px(12.)))
        .child(Icon::Folder.in_colour(theme.faint).size(px(15.)))
        .child(div().min_w_0().truncate().child(folder.name.clone()))
}

/// A file that changed, with how many of its stamps were not sent, `not_sent`, and how it changed.
fn file(
    file: &FileView,
    not_sent: usize,
    selection: Selection,
    theme: &Theme,
    run: &Run,
) -> Stateful<Div> {
    let path = file.path.clone();
    let name = div().min_w_0().truncate().child(file.name.clone());
    let name = if file.status == FileStatus::Deleted {
        name.line_through()
    } else {
        name
    };
    entry(file.depth, PAST_THE_CHEVRON, selection, theme)
        .id(SharedString::from(format!("file:{}", file.path)))
        .text_color(match selection {
            Selection::At => theme.text,
            Selection::Elsewhere => theme.text_2,
        })
        .on_click({
            let run = Rc::clone(run);
            move |_, window, cx| run(ChangeCommand::SelectFile { path: path.clone() }, window, cx)
        })
        .child(
            match file.stands.is_viewed {
                true => Icon::Check.in_colour(theme.accent_text),
                false => Icon::File.in_colour(theme.faint),
            }
            .size(px(15.)),
        )
        .child(name)
        // The check of one that I viewed says more than that it is new.
        .children((file.stands.is_new && !file.stands.is_viewed).then(|| {
            let named = format!("is-new:{}", file.path);
            div()
                .debug_selector(move || named)
                .flex_none()
                .text_color(theme.yellow)
                .child("•")
        }))
        .child(
            div()
                .ml_auto()
                .flex()
                .flex_none()
                .items_center()
                .gap(px(8.))
                .text_size(px(11.5))
                .text_color(theme.accent_text)
                .children((not_sent > 0).then(|| {
                    let named = format!("not-sent:{}", file.path_in_repository);
                    let number = div()
                        .id("not-sent")
                        .debug_selector(move || named)
                        .px(px(5.))
                        .rounded(px(7.))
                        .bg(theme.accent)
                        .text_color(theme.bg)
                        .child(not_sent.to_string());
                    match file.stands.is_kept {
                        true => number
                            .tooltip(|window, cx| Tooltip::new(words::KEPT_HERE).build(window, cx)),
                        false => number,
                    }
                }))
                .child(words::file_mark(&file.status)),
        )
}

/// A file that did not change. A click selects it, and opens nothing.
fn unchanged(
    file: &UnchangedFile,
    selection: Selection,
    theme: &Theme,
    run: &Run,
) -> Stateful<Div> {
    let path = file.path.clone();
    let run = Rc::clone(run);
    entry(file.depth, PAST_THE_CHEVRON, selection, theme)
        .id(SharedString::from(format!("file:{}", file.path)))
        .text_color(match selection {
            Selection::At => theme.text,
            Selection::Elsewhere => theme.text_2,
        })
        .on_click(move |_, window, cx| {
            let path = path.clone();
            run(ChangeCommand::SelectUnchanged { path }, window, cx)
        })
        .child(Icon::File.in_colour(theme.faint).size(px(15.)))
        .child(div().min_w_0().truncate().child(file.name.clone()))
}
