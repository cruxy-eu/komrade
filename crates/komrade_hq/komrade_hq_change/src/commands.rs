//! The commands of a change by their names, with their keys, and what the palette offers of them.

use komrade_hq_shell::{Focus, Group, Kind, Named, Offer, Page, Symbol, Then, Zoom, command_for};
use komrade_review_api::{StampKind, Verdict};
use komrade_review_diff::FileStatus;

use crate::answers::AnswerCommand;
use crate::finding::{Found, FoundFile};
use crate::finishing::{FinishingCommand, FinishingStage};
use crate::list::ListCommand;
use crate::options::FileTree;
use crate::overview::OverviewView;
use crate::ring::RingInput;
use crate::selection::Selection;
use crate::state::{ChangeCommand, ChangeState};
use crate::tree::TreeRow;
use crate::view::{ChangeView, Code, FilesView};
use crate::words;

/// Every named command of a change. The keys are fixed.
pub const COMMANDS: &[Named<ChangeCommand, ChangeState>] = &[
    Named::new(
        "Hide or show the files",
        Group::Window,
        Kind::Often,
        ChangeCommand::ToggleFileTree,
        |_| true,
    )
    .with_symbol(Symbol::Files)
    .with_keys("⌥F", &["alt-f"]),
    Named::new(
        "Collapse or expand the file",
        Group::Changes,
        Kind::Moves,
        ChangeCommand::ToggleFold,
        |change: &ChangeState| {
            code_in_front(change).is_some_and(|files| files.code.head().is_some())
        },
    )
    .with_keys("X", &["x"]),
    Named::new(
        "Whole file or its diff",
        Group::Changes,
        Kind::Acts,
        ChangeCommand::ToggleWhole,
        |change: &ChangeState| {
            code_in_front(change).is_some_and(|files| files.code.head().is_some())
        },
    )
    .with_symbol(Symbol::File)
    .with_keys("W", &["w"]),
    Named::new(
        "Collapse or expand its folder",
        Group::Changes,
        Kind::Moves,
        ChangeCommand::ToggleFolderOfFile,
        is_in_a_folder,
    )
    .with_keys("⇧X", &["shift-x"]),
    Named::new(
        "One file or every file",
        Group::Changes,
        Kind::Acts,
        ChangeCommand::ToggleScope,
        |change: &ChangeState| code_in_front(change).is_some(),
    )
    .with_symbol(Symbol::File)
    .with_keys("⌥A", &["alt-a"]),
    Named::new(
        "Split or unified diff",
        Group::Changes,
        Kind::Often,
        ChangeCommand::ToggleLayout,
        |change: &ChangeState| code_in_front(change).is_some(),
    )
    .with_symbol(Symbol::Columns),
    Named::new(
        "Only the new files or every one",
        Group::Changes,
        Kind::Acts,
        ChangeCommand::ToggleNew,
        |change: &ChangeState| {
            let marks = change.side().marks.as_ref();
            code_in_front(change).is_some() && marks.is_some_and(|marks| marks.new.is_some())
        },
    )
    .with_symbol(Symbol::Filter),
    Named::new(
        "I have seen this change",
        Group::Changes,
        Kind::Acts,
        ChangeCommand::MarkSeen,
        |change: &ChangeState| code_in_front(change).is_some(),
    )
    .with_keys("R", &["r"]),
    Named::new(
        "Finish the review",
        Group::Changes,
        Kind::Acts,
        ChangeCommand::Finishing(FinishingCommand::Open),
        ChangeState::can_be_reviewed,
    )
    .with_keys("⇧R", &["shift-r"]),
    Named::new(
        "File viewed or not",
        Group::Changes,
        Kind::Acts,
        ChangeCommand::ToggleViewed,
        |change: &ChangeState| {
            // With a selection the letter is the one of the voice.
            let is_free = |files: &FilesView| files.selection.is_none_or(|it| it.is_empty());
            code_in_front(change).is_some_and(|files| files.at.is_some() && is_free(files))
        },
    )
    .with_symbol(Symbol::File)
    .with_keys("V", &["v"]),
    Named::new(
        "List only the changed files",
        Group::Changes,
        Kind::Acts,
        ChangeCommand::ToggleListing,
        |change: &ChangeState| change.side().lists.len() > 1,
    )
    .with_symbol(Symbol::File),
    // ⌘+ is ⌘= on a keyboard that has + over =, and reaches the app as either, with or without its shift.
    Named::new(
        "Larger text",
        Group::Window,
        Kind::Acts,
        ChangeCommand::ZoomIn,
        |change: &ChangeState| can_zoom(change, Zoom::larger),
    )
    .with_keys("⌘+", &["cmd-+", "cmd-=", "cmd-shift-="]),
    Named::new(
        "Smaller text",
        Group::Window,
        Kind::Acts,
        ChangeCommand::ZoomOut,
        |change: &ChangeState| can_zoom(change, Zoom::smaller),
    )
    .with_keys("⌘−", &["cmd--"]),
    Named::new(
        "Actual size",
        Group::Window,
        Kind::Acts,
        ChangeCommand::ZoomReset,
        |change: &ChangeState| can_zoom(change, |_| Zoom::ACTUAL),
    )
    .with_keys("⌘0", &["cmd-0"]),
    Named::new(
        "Copy the selection",
        Group::Window,
        Kind::Acts,
        ChangeCommand::Copy,
        |change: &ChangeState| {
            let selection = code_in_front(change).and_then(|files| files.selection);
            selection.is_some_and(|selection| !selection.is_empty())
        },
    )
    .with_keys("⌘C", &["cmd-c"]),
    Named::new(
        "Select all of the code",
        Group::Window,
        Kind::Acts,
        ChangeCommand::SelectAll,
        |change: &ChangeState| {
            code_in_front(change).is_some_and(|files| !matches!(files.code, Code::NoFile))
        },
    )
    .with_keys("⌘A", &["cmd-a"]),
    Named::new(
        "Hide or show the overview",
        Group::Changes,
        Kind::Often,
        ChangeCommand::ToggleOverview,
        |change: &ChangeState| change.has_an_overview(),
    )
    .with_keys("I", &["i"]),
    Named::new(
        "Go to the stack",
        Group::Changes,
        Kind::Moves,
        ChangeCommand::GoToTheStack,
        ChangeState::has_a_stack,
    )
    .with_keys("S", &["s"]),
    Named::new(
        "Send the stamps",
        Group::Changes,
        Kind::Acts,
        ChangeCommand::Send,
        |change: &ChangeState| code_in_front(change).is_some() || has_stamps_in_front(change),
    )
    .with_keys("⇧T", &["shift-t"]),
    Named::new(
        "The list of the stamps",
        Group::Changes,
        Kind::Often,
        ChangeCommand::InTheList(ListCommand::Toggle),
        has_stamps_in_front,
    ),
    // `⏎` does this only where an answer is, so the line names no key.
    Named::new(
        "Read the answer to the stamp",
        Group::Changes,
        Kind::Moves,
        ChangeCommand::Answer(AnswerCommand::Open),
        ChangeState::has_an_answer_here,
    ),
];

/// The commands of the stamps. Their letters are theirs while a line is marked or code is selected, and do what they do
/// anywhere else at any other time, so they are a table of their own.
pub const STAMPS: &[Named<ChangeCommand, ChangeState>] = &[
    stamp("Stamp: why?", StampKind::Why, "W", &["w"]),
    stamp("Stamp: test", StampKind::Test, "T", &["t"]),
    stamp("Stamp: keep", StampKind::Keep, "K", &["k"]),
    stamp("Stamp: rename", StampKind::Rename, "R", &["r"]),
    stamp("Stamp: bad", StampKind::Bad, "B", &["b"]),
    stamp("Stamp: overdone", StampKind::Overdone, "O", &["o"]),
    stamp("Stamp: delete", StampKind::Delete, "D", &["d"]),
    stamp("Stamp: move", StampKind::Move, "M", &["m"]),
    stamp("Stamp: prove it", StampKind::ProveIt, "P", &["p"]),
    Named::new(
        "Take the stamp off",
        Group::Changes,
        Kind::Acts,
        ChangeCommand::TakeOff,
        ChangeState::has_the_letters,
    )
    .with_keys("U ⌫", &["u", "backspace"]),
    Named::new(
        "Write my own words on the code",
        Group::Changes,
        Kind::Acts,
        ChangeCommand::WriteWords,
        ChangeState::has_the_letters,
    )
    .with_keys("C", &["c"]),
];

const fn stamp(
    name: &'static str,
    kind: StampKind,
    caps: &'static str,
    keys: &'static [&'static str],
) -> Named<ChangeCommand, ChangeState> {
    let command = ChangeCommand::Stamp { kind };
    Named::new(
        name,
        Group::Changes,
        Kind::Acts,
        command,
        ChangeState::has_the_letters,
    )
    .with_keys(caps, keys)
}

/// The command that `key` runs while the letters are those of the stamps, on `selection`: a marked line, which selects no
/// code, or code that is selected.
pub(crate) fn of_the_stamps(key: &str, selection: Selection) -> Option<ChangeCommand> {
    match key {
        "escape" => Some(ChangeCommand::EndSelection),
        "v" if !selection.is_empty() => Some(ChangeCommand::Speak),
        key => command_for(STAMPS, key, Focus::Tab),
    }
}

/// The command that `key` runs in the list of the stamps. No letter does there what it does elsewhere.
pub(crate) fn in_the_list(key: &str) -> Option<ChangeCommand> {
    let command = match key {
        "down" => ListCommand::Next,
        "up" => ListCommand::Previous,
        "enter" => ListCommand::Choose,
        "backspace" | "u" => ListCommand::TakeOff,
        "c" => ListCommand::WriteWords,
        "escape" => ListCommand::Close,
        "shift-t" => return Some(ChangeCommand::Send),
        key if key.trim_start_matches("shift-").chars().count() == 1 => ListCommand::Nothing,
        _ => return None,
    };
    Some(ChangeCommand::InTheList(command))
}

/// The command that `key` runs while the ring is there. One that is on it does what it does without the ring, and any other
/// closes it.
pub(crate) fn on_the_ring(key: &str) -> ChangeCommand {
    let close = ChangeCommand::Ring(RingInput::Close);
    match key {
        "v" => ChangeCommand::Speak,
        key => command_for(STAMPS, key, Focus::Tab).unwrap_or(close),
    }
}

/// The same while I may go on typing words whose field closed by itself: only a key that is no text does something.
pub(crate) fn in_the_list_while_i_type(key: &str) -> Option<ChangeCommand> {
    match key {
        "down" | "up" | "escape" => in_the_list(key),
        key if key.starts_with("cmd-") || key.starts_with("ctrl-") => in_the_list(key),
        _ => Some(ChangeCommand::InTheList(ListCommand::Nothing)),
    }
}

/// The same on the code: a key that is no text says first that I saw it, and does what it does from then on.
pub(crate) fn on_the_code_while_i_type(key: &str) -> Option<ChangeCommand> {
    match key {
        "down" | "up" | "left" | "right" | "escape" => Some(ChangeCommand::SeeTheFieldClosed),
        key if key.starts_with("cmd-") || key.starts_with("ctrl-") => None,
        _ => Some(ChangeCommand::InTheList(ListCommand::Nothing)),
    }
}

/// The command that `key` runs in the overview, which shows `overview`.
pub(crate) fn in_the_overview(key: &str, overview: &OverviewView) -> Option<ChangeCommand> {
    match key {
        "escape" => Some(ChangeCommand::LeaveTheOverview),
        key => {
            let command = overview.command_for(key, Focus::Tab)?;
            Some(ChangeCommand::InTheOverview(command))
        }
    }
}

/// The command that `key` runs while the strip that finishes a review is open and the keys are not in its words. The rest of
/// the keys do what they do without it, so I can go on reading.
pub(crate) fn in_the_review(key: &str, stage: &FinishingStage) -> Option<ChangeCommand> {
    let choose = |verdict| match stage {
        FinishingStage::Choosing { .. } | FinishingStage::Writing { .. } => {
            FinishingCommand::Choose { verdict }
        }
        FinishingStage::OnItsWay { .. } | FinishingStage::NotKnown { .. } => {
            FinishingCommand::Nothing
        }
    };
    let command = match key {
        "a" => choose(Verdict::Approve),
        "r" => choose(Verdict::RequestChanges),
        "c" => choose(Verdict::Comment),
        "escape" => FinishingCommand::Close,
        // What it does elsewhere is not what I mean by it here.
        "enter" => match stage {
            FinishingStage::Choosing {
                chosen: Some(_), ..
            }
            | FinishingStage::Writing { .. }
            | FinishingStage::NotKnown { .. } => FinishingCommand::Finish,
            FinishingStage::Choosing { chosen: None, .. } | FinishingStage::OnItsWay { .. } => {
                FinishingCommand::Nothing
            }
        },
        _ => return None,
    };
    Some(ChangeCommand::Finishing(command))
}

/// The command that `key` runs in the field for the words of a review.
pub(crate) fn in_the_words_of_a_review(key: &str) -> Option<ChangeCommand> {
    let command = match key {
        "enter" => FinishingCommand::Finish,
        "escape" => FinishingCommand::LeaveWords,
        _ => return None,
    };
    Some(ChangeCommand::Finishing(command))
}

/// The command that `key` runs in the field for my own words.
pub(crate) fn in_the_field(key: &str) -> Option<ChangeCommand> {
    match key {
        "enter" => Some(ChangeCommand::KeepWords),
        "escape" => Some(ChangeCommand::LeaveWords),
        _ => None,
    }
}

/// What the window shows of the files of the change, while it shows some.
fn files(change: &ChangeState) -> Option<&FilesView> {
    match change.view() {
        ChangeView::Files(files) => Some(files),
        _ => None,
    }
}

/// The same, while the code of them is what the main area shows.
fn code_in_front(change: &ChangeState) -> Option<&FilesView> {
    files(change).filter(|_| change.code_is_in_front())
}

/// Whether something of mine is on the code that is in front, also while its diff cannot be shown.
fn has_stamps_in_front(change: &ChangeState) -> bool {
    change.code_is_in_front() && change.stamps().are_there
}

/// Whether the file I am at is in a folder of the file tree that is drawn.
fn is_in_a_folder(change: &ChangeState) -> bool {
    let side = change.side();
    let tree = &side.tree;
    let in_sight = side
        .at
        .and_then(|at| tree.in_sight(tree.sight_of(at)?))
        .map(|(row, _)| row);
    change.options().file_tree == FileTree::Shown
        && match in_sight {
            // The folder is collapsed, and holds the file out of sight.
            Some(TreeRow::Folder(_)) => true,
            Some(row @ (TreeRow::File(_) | TreeRow::Unchanged(_))) => row.depth() > 0,
            None => false,
        }
}

/// Whether the code is drawn, and `other` is another size of it than it has.
fn can_zoom(change: &ChangeState, other: impl Fn(Zoom) -> Zoom) -> bool {
    let zoom = change.options().zoom;
    code_in_front(change).is_some() && other(zoom) != zoom
}

/// What the palette offers of the change on `page`, next to its commands.
pub(crate) fn offers(change: &ChangeState, page: &Page) -> Vec<Offer<ChangeCommand>> {
    match page {
        page if *page == Page::DISPLAY_OPTIONS => display_options(change),
        page if *page == Page::FILES => found(change),
        _ => Vec::new(),
    }
}

/// The files that I look for by name. Choosing one is a click on it at the side.
fn found(change: &ChangeState) -> Vec<Offer<ChangeCommand>> {
    let files = change.found().files.iter();
    let line = |file: &FoundFile| Offer {
        id: format!("file:{}", file.path),
        under: words::caption_of_the_found(&file.is),
        kind: None,
        symbol: Some(symbol_of(&file.is)),
        title: file.name().to_owned(),
        beside: file.folder().to_owned(),
        right: words::mark_of_the_found(&file.is).to_owned(),
        mark: None,
        words: file.path.to_string(),
        command: match file.is {
            Found::Changed { .. } => ChangeCommand::SelectFile {
                path: file.path.clone(),
            },
            Found::Unchanged => ChangeCommand::SelectUnchanged {
                path: file.path.clone(),
            },
        },
        then: Then::Closes,
    };
    files.map(line).collect()
}

/// What a file that I found is drawn as, which is how it is drawn at the side.
fn symbol_of(is: &Found) -> Symbol {
    match is {
        Found::Unchanged => Symbol::File,
        Found::Changed { status, stands } => {
            let is_gone = *status == FileStatus::Deleted;
            match (is_gone, stands.is_viewed) {
                (true, true) => Symbol::ViewedGoneFile,
                (true, false) => Symbol::GoneFile,
                (false, true) => Symbol::ViewedFile,
                (false, false) => Symbol::File,
            }
        }
    }
}

/// The lines of Display options, each with the value it has. Choosing one goes to its next value.
fn display_options(change: &ChangeState) -> Vec<Offer<ChangeCommand>> {
    let options = change.options();
    let line = |id: &str, title: &str, value: String, command| Offer {
        id: format!("option:{id}"),
        under: "",
        kind: None,
        symbol: Some(Symbol::Options),
        title: title.to_owned(),
        beside: String::new(),
        right: value,
        mark: None,
        words: String::new(),
        command,
        then: Then::Stays,
    };
    vec![
        line(
            "file-tree",
            "Files at the side",
            words::file_tree(options.file_tree).to_owned(),
            ChangeCommand::ToggleFileTree,
        ),
        line(
            "files",
            "Files",
            words::scope(options.scope).to_owned(),
            ChangeCommand::ToggleScope,
        ),
        line(
            "opens-on",
            "Open a change on",
            words::opens_on(options.opens_on).to_owned(),
            ChangeCommand::OpenChangesOn {
                opens_on: options.opens_on.next(),
            },
        ),
        line(
            "overview",
            "Overview",
            words::overview_layout(options.overview).to_owned(),
            ChangeCommand::LayOutTheOverview {
                layout: options.overview.toggled(),
            },
        ),
        line(
            "code-size",
            "Code size",
            words::code_size(options.zoom),
            ChangeCommand::ZoomRound,
        ),
    ]
}
