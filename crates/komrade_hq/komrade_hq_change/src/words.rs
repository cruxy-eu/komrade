//! What the view of a change says in words: why it shows no files, how many it has, and what a diff is headed by.

use komrade_hq_shell::{
    ChangeRef, Connection, FilePath, Goes, Refusal, Toast, ToastSubject, ToastTone, Zoom,
};
use komrade_kernel::RepositoryCode;
use komrade_review_api::{
    DraftError, FetchFailure, FileAtHead, MarkSeenError, MarkViewedError, ReadFileError,
    ReplyStands, Sits, Span, StampKind, Thread,
};
use komrade_review_diff::{FileStatus, LineRange, OnlySide};

use crate::answers::SaidBy;
use crate::drafting::{Does, NotWritten};
use crate::finding::{FOUND_AT_MOST, Found, FoundNote};
use crate::list::{RowPlace, RowStands, StampRow};
use crate::marking::{Answered, ChangeMark, NotMarked};
use crate::options::{DiffScope, FileTree, OpensOn, OverviewLayout};
use crate::ring::InRow;
use crate::sending::{Behind, CannotSend};
use crate::side::{Listing, SideNote};
use crate::since::{MarksNote, MarksView, NthNew, Shows};
use crate::stamps::{NoPlace, StampView};
use crate::state::NotRead;
use crate::view::{
    About, ChangeHead, ChangeView, ChecksMark, FileHead, Fold, HIGHLIGHTED_UP_TO_LINES, HunkView,
    Missing, NoFiles, Syntax,
};

/// What the window says where the files of the shown row would be, when it has none to show: a line, and a
/// quieter one under it. Nothing while it shows files.
///
/// `stream` is how the stream of the shown change stands: while review said nothing of the change, that is why.
pub fn no_files(change: &ChangeView, stream: Connection) -> Option<(&'static str, &'static str)> {
    match change {
        ChangeView::Files(_) => None,
        ChangeView::NoSelection => Some(("Nothing selected", "J and K move through the inbox.")),
        ChangeView::NoBranch => Some((
            "No branch",
            "This row names no branch, so there is nothing to compare.",
        )),
        ChangeView::Waiting => Some(missing(Missing::NotSaid, stream)),
        ChangeView::NoPullRequest => Some(missing(Missing::NoPullRequest, stream)),
        ChangeView::NoBase => Some(missing(Missing::NoBase, stream)),
        ChangeView::Fetching => Some(missing(Missing::Fetching, stream)),
        ChangeView::TooLarge => Some(missing(Missing::TooLarge, stream)),
        ChangeView::Unavailable(why) => Some(missing(Missing::Unavailable(*why), stream)),
        ChangeView::Unreadable => Some(missing(Missing::Unreadable, stream)),
    }
}

/// What stands in the place of the files of a change that has none.
pub const NO_FILE: (&str, &str) = ("No files", "This change has no file.");

/// Why a change shows no files: a line, and a quieter one under it. `stream` is how its stream stands.
pub fn missing(why: Missing, stream: Connection) -> (&'static str, &'static str) {
    match why {
        Missing::NotSaid => match stream {
            Connection::Live | Connection::Connecting => (
                "No diff yet",
                "Waiting for review to say what this change does to its files.",
            ),
            Connection::NoDaemon => (
                "No daemon",
                "No daemon answers, so nothing says what this change does.",
            ),
            Connection::NotServed => (
                "Not served",
                "The daemon does not serve the files of a change as this app reads them.",
            ),
            Connection::NotKnown => ("Not known", "Review does not know a change of this branch."),
            Connection::TooLarge => (
                "Too large",
                "The daemon says more of this change at once than this app takes.",
            ),
        },
        Missing::NoPullRequest => (
            "No pull request",
            "No pull request of this branch is known, and no checkout says which commit it is at.",
        ),
        Missing::NoBase => (
            "Nothing to compare with",
            "Nothing says which branch this one was started from.",
        ),
        Missing::Fetching => ("Fetching", "The commits of this change are on their way."),
        Missing::TooLarge => (
            "No diff",
            "The diff of this change is too large to show. A new commit is read again.",
        ),
        Missing::Unavailable(why) => ("No diff", unavailable(why)),
        Missing::Unreadable => ("No diff", "What review said of this change is no patch."),
    }
}

/// Why one change of several shows no files, in the same way.
pub fn no_files_of(why: NoFiles, stream: Connection) -> (&'static str, &'static str) {
    match why {
        NoFiles::Missing(why) => missing(why, stream),
        NoFiles::HasNone => NO_FILE,
        NoFiles::NothingNew => (
            "Nothing new here",
            "I have seen every file of this change. All lists them.",
        ),
    }
}

/// What stands before the branch of a change that has no pull request, where the number of one would be.
pub const NO_PULL_REQUEST: &str = "no pull request";

/// What stands behind that branch: what it is compared with.
pub fn compared_with(base: &str) -> String {
    format!("against {base}")
}

/// That the files of a change are the ones of its checkout, as it was at `moment`. A change that has a pull request says
/// so in words, as its files could be the ones that were pushed.
pub fn as_of(about: &About, moment: &str) -> String {
    match about {
        About::PullRequest { .. } => format!("what is here, as of {moment}"),
        About::NotSaid | About::NoPullRequest { .. } => format!("as of {moment}"),
    }
}

/// All that the head of a change says on its line, which a narrow window cuts. `moment` is when its files were fetched from
/// its checkout.
pub fn whole_line(head: &ChangeHead, moment: Option<&str>) -> String {
    let mut said: Vec<String> = head.repository.clone().into_iter().collect();
    match &head.about {
        About::PullRequest {
            number,
            title,
            draft,
            author,
            base,
            checks,
        } => {
            said.extend([reference(head.code.as_ref(), *number), title.clone()]);
            said.extend(by_whom_and_into(author.as_deref(), base.as_deref()));
            said.extend(draft.then(|| DRAFT.to_owned()));
            said.extend(checks.map(|it| self::checks(it).to_owned()));
        }
        About::NotSaid => said.push(head.change.branch.clone()),
        About::NoPullRequest { base } => {
            said.extend([NO_PULL_REQUEST.to_owned(), head.change.branch.clone()]);
            said.extend(base.as_deref().map(compared_with));
        }
    }
    said.extend(moment.map(|moment| as_of(&head.about, moment)));
    said.join(" · ")
}

/// That a pull request is not ready to be looked at.
pub const DRAFT: &str = "draft";

/// How a pull request is called, as its card calls it: `w#12` with the code of its repository, and `#12` when that has
/// none.
pub fn reference(code: Option<&RepositoryCode>, number: u64) -> String {
    let code = code.map(ToString::to_string).unwrap_or_default();
    format!("{code}#{number}")
}

/// Who opened a pull request that is not mine, and the branch it merges into when that is no default branch: `by robin`,
/// `into release/2`, or `by robin into release/2`.
pub fn by_whom_and_into(author: Option<&str>, base: Option<&str>) -> Option<String> {
    let author = author.map(|author| format!("by {author}"));
    let base = base.map(|base| format!("into {base}"));
    let said: Vec<String> = author.into_iter().chain(base).collect();
    (!said.is_empty()).then(|| said.join(" "))
}

/// How the checks of a pull request stand.
pub fn checks(checks: ChecksMark) -> &'static str {
    match checks {
        ChecksMark::Passed => "checks passed",
        ChecksMark::Running => "checks run",
        ChecksMark::Failed => "a check failed",
    }
}

/// The mark of a file that changed: `M`, `A` for one that is new, and `D` for one that is gone.
pub fn file_mark(status: &FileStatus) -> &'static str {
    match status {
        FileStatus::Added | FileStatus::Copied { .. } => "A",
        FileStatus::Deleted => "D",
        FileStatus::Modified | FileStatus::Renamed { .. } => "M",
    }
}

/// The mark of a file that I found by its name, which one that did not change has none of.
pub(crate) fn mark_of_the_found(is: &Found) -> &'static str {
    match is {
        Found::Changed { status, .. } => file_mark(status),
        Found::Unchanged => "",
    }
}

/// What a file that I found by its name stands under.
pub(crate) fn caption_of_the_found(is: &Found) -> &'static str {
    match is {
        Found::Changed { .. } => "Changed",
        Found::Unchanged => "Files",
    }
}

/// Why not every file that has my words is listed.
pub fn found_note(note: &FoundNote) -> String {
    match note {
        FoundNote::More => format!("These are the first {FOUND_AT_MOST}: more words find fewer."),
        FoundNote::Side(note) => side_note(note),
    }
}

/// How the files at the side are listed, as the head of them says it.
pub fn listing(listing: Listing) -> &'static str {
    match listing {
        Listing::Files => "Files",
        Listing::Changed => "Changed",
    }
}

/// Which of the files that changed are listed.
pub fn shows(shows: Shows) -> &'static str {
    match shows {
        Shows::New => "New",
        Shows::All => "All",
    }
}

/// How many of the files I viewed: `6 of 14 viewed`.
pub fn viewed(marks: &MarksView) -> String {
    format!("{} of {} viewed", marks.viewed, marks.files)
}

/// Where a file is among the new ones: `2 of 3 new`.
pub fn nth_new(at: NthNew) -> String {
    format!("{} of {} new", at.nth, at.of)
}

/// What there is to say under the files that changed: why none of them is told apart as new, or which are not changed any
/// more since my last look.
pub fn marks_note(marks: &MarksView) -> Option<String> {
    match (marks.note, marks.left.as_slice()) {
        (Some(MarksNote::NothingNew), _) => Some("Nothing new since my last look.".to_owned()),
        (Some(MarksNote::Lost), _) => Some(
            "Review no longer has what I saw of this change, so all of it counts as new."
                .to_owned(),
        ),
        (None, []) => None,
        (None, [only]) => Some(format!("No longer changed since my last look: {only}")),
        (None, [first, others @ ..]) => Some(format!(
            "No longer changed since my last look: {first} and {} more",
            others.len()
        )),
    }
}

/// What the window says when something was not taken back, or not set again.
pub(crate) fn not_gone(goes: Goes) -> &'static str {
    match goes {
        Goes::Back => "It was not taken back",
        Goes::Again => "It was not set again",
    }
}

/// What the window says when review did not set `asked`.
pub(crate) fn nothing_marked(asked: Option<&Answered>) -> &'static str {
    let Some(Answered { mark, history }) = asked else {
        return "Nothing was marked";
    };
    match (history, mark) {
        (Some(history), _) => not_gone(history.goes),
        // The mark before it was set.
        (None, ChangeMark::Read(_)) => "Marked as seen, but still unread",
        (
            None,
            ChangeMark::Seen(_)
            | ChangeMark::NotSeen(_)
            | ChangeMark::NotRead(_)
            | ChangeMark::Viewed(_)
            | ChangeMark::NotViewed(_),
        ) => "Nothing was marked",
    }
}

pub(crate) fn not_marked(why: &NotMarked) -> String {
    match why {
        NotMarked::NotSeen(MarkSeenError::NotHeld { .. }) => {
            "Review does not have this head of the change any more.".to_owned()
        }
        NotMarked::NotSeen(MarkSeenError::NotRead { reason })
        | NotMarked::NotAnswered { reason } => reason.clone(),
        NotMarked::NotSeen(error) => sentence(&error.to_string()),
        NotMarked::NotUnseen(error) => sentence(&error.to_string()),
        NotMarked::NotRead(error) | NotMarked::NotUnread(error) => sentence(&error.to_string()),
        NotMarked::NotViewed(
            MarkViewedError::AnotherHead { .. } | MarkViewedError::AnotherBase { .. },
        ) => "The change moved on since, so the file may be another one.".to_owned(),
        NotMarked::NotViewed(error) => sentence(&error.to_string()),
    }
}

/// Why the side does not list every file.
pub fn side_note(note: &SideNote) -> String {
    match note {
        SideNote::Reading => "Reading the files…".to_owned(),
        SideNote::Unavailable { reason } => format!("The files cannot be read: {reason}"),
        SideNote::Refused(Refusal::Unreachable) => {
            "No daemon answers, so nothing says which files there are.".to_owned()
        }
        SideNote::Refused(Refusal::NotServed) => {
            "The daemon is older than this app, and does not list the files.".to_owned()
        }
        SideNote::Refused(Refusal::NotKnown) => {
            "The daemon does not know this worktree yet.".to_owned()
        }
        SideNote::Refused(Refusal::TooLarge) => {
            "The daemon lists more files at once than this app takes.".to_owned()
        }
        SideNote::Refused(Refusal::Closed) => "The daemon cannot list the files now.".to_owned(),
        SideNote::Outdated(Refusal::Closed) => {
            "The daemon cannot list the files now: these are the last ones.".to_owned()
        }
        SideNote::Outdated(Refusal::TooLarge) => {
            "The daemon lists more files at once than this app takes: these are the last ones."
                .to_owned()
        }
        SideNote::Outdated(Refusal::Unreachable) => {
            "No daemon answers: these are the files that it listed last.".to_owned()
        }
        SideNote::Outdated(Refusal::NotServed) => {
            "The daemon no longer lists the files: these are the last ones.".to_owned()
        }
        SideNote::Outdated(Refusal::NotKnown) => {
            "The daemon no longer knows this worktree: these are its last files.".to_owned()
        }
        SideNote::LeftOut { files: 1 } => "1 more file is not listed.".to_owned(),
        SideNote::LeftOut { files } => format!("{files} more files are not listed."),
    }
}

/// Why the commits of a change cannot be fetched, as a sentence.
fn unavailable(why: FetchFailure) -> &'static str {
    match why {
        FetchFailure::Unreachable => {
            "Its commits cannot be fetched: its forge cannot be reached, or does not let git read this repository. A refresh tries again."
        }
        FetchFailure::NoLogin => {
            "Its commits cannot be fetched: its forge wants a login over HTTPS, and git has none that it takes. A refresh tries again."
        }
        FetchFailure::RefNotFound => {
            "Its commits cannot be fetched: its forge no longer has its pull request, or the branch it merges into."
        }
        FetchFailure::HeadNotFound => {
            "Its commits cannot be fetched: its branch was pushed again. A refresh brings its new head."
        }
        FetchFailure::NotConfigured => {
            "Its commits cannot be fetched: komrade has no access of its own to this forge."
        }
        FetchFailure::NoMergeBase => {
            "Its commits cannot be compared: it shares no history with the branch it merges into."
        }
        FetchFailure::Failed => {
            "Its commits cannot be read: review's clone of its repository failed."
        }
        FetchFailure::SwitchedOff => {
            "Its commits are not on this machine, and asking its forge is switched off in the menu bar."
        }
    }
}

/// A value of the line Files at the side of Display options.
pub fn file_tree(tree: FileTree) -> &'static str {
    match tree {
        FileTree::Shown => "Shown",
        FileTree::Hidden => "Hidden",
    }
}

/// A value of the line Files of Display options.
pub fn scope(scope: DiffScope) -> &'static str {
    match scope {
        DiffScope::OneFile => "One at a time",
        DiffScope::AllFiles => "All, one after the other",
    }
}

/// A value of the line "Open a change on" of Display options.
pub fn opens_on(opens_on: OpensOn) -> &'static str {
    match opens_on {
        OpensOn::SinceMyLastLook => "The files since my last look",
        OpensOn::AllFiles => "All files",
        OpensOn::Overview => "The overview",
    }
}

/// A value of the line Overview of Display options.
pub fn overview_layout(layout: OverviewLayout) -> &'static str {
    match layout {
        OverviewLayout::OverTheCode => "Slides over the code",
        OverviewLayout::InPlaceOfTheCode => "Replaces the code",
    }
}

/// A value of the line Code size of Display options: `110%`.
pub fn code_size(zoom: Zoom) -> String {
    format!("{}%", zoom.percent())
}

/// How many files a change has: `1 file`, `14 files`.
pub fn files(count: usize) -> String {
    match count {
        1 => "1 file".to_owned(),
        count => format!("{count} files"),
    }
}

/// How many lines are added: `+86`.
pub fn added(lines: u32) -> String {
    format!("+{lines}")
}

/// How many lines are removed: `−12`.
pub fn removed(lines: u32) -> String {
    format!("−{lines}")
}

/// What became of a file, for one that is not where and what it was: `new file`, `deleted`, `moved from src/a.rs`.
pub fn file_status(status: &FileStatus) -> Option<String> {
    match status {
        FileStatus::Modified => None,
        FileStatus::Added => Some("new file".to_owned()),
        FileStatus::Deleted => Some("deleted".to_owned()),
        FileStatus::Renamed { from } => Some(format!("moved from {from}")),
        FileStatus::Copied { from } => Some(format!("copied from {from}")),
    }
}

/// What the window says where the lines of a collapsed file would be: a line, and a quieter one under it.
pub fn collapsed(head: &FileHead) -> (&'static str, &'static str) {
    if head.generated {
        (
            "Generated file",
            "A lockfile or a generated file starts collapsed. X or a click shows its lines.",
        )
    } else {
        ("Collapsed", "X or a click shows its lines.")
    }
}

/// What the window says where the lines of a file would be when it shows none, and why: it is collapsed, it is no
/// text, or no line of it changed.
pub fn no_lines(head: &FileHead) -> (&'static str, &'static str) {
    match head.fold {
        Fold::Collapsed => collapsed(head),
        Fold::Expanded if head.binary => (
            "No text",
            "This file is no text, so it has no lines to show.",
        ),
        Fold::Expanded => ("No lines", "No line of this file changed."),
    }
}

/// What the head of a diff says of the file beyond what became of it: that a tool wrote it, and that it is too
/// long for the colours of its syntax.
pub fn remarks(head: &FileHead) -> Vec<String> {
    let generated = head.generated.then(|| "generated".to_owned());
    let plain = (head.syntax == Syntax::Plain)
        .then(|| format!("no colours over {HIGHLIGHTED_UP_TO_LINES} lines"));
    let whole = head.extent.is_whole().then(|| "whole file".to_owned());
    generated.into_iter().chain(plain).chain(whole).collect()
}

/// What the window says when the file at `path` does not open whole.
pub fn does_not_open(path: &FilePath) -> String {
    format!("{path} does not open whole")
}

/// Why there is no more of a file that is on `side` alone than its diff has.
pub fn is_all_there(side: OnlySide) -> &'static str {
    match side {
        OnlySide::New => "The change made this file, so its diff has every line.",
        OnlySide::Old => "The change deleted this file. Its diff has every line that it had.",
    }
}

/// Why a text does not open whole when git shows no lines of what the change does to it.
pub const WAS_BINARY: &str = "It was binary before the change, so its diff has no lines.";

/// Why a file that is not text does not open whole. Of a text there is nothing to say.
pub fn no_text(file: &FileAtHead) -> String {
    match file {
        FileAtHead::Text { .. } => String::new(),
        FileAtHead::Binary { bytes } => format!("It is binary, of {}.", size(*bytes)),
        FileAtHead::TooLarge { bytes, most } => format!(
            "It is {}, and a file of more than {} is not read.",
            size(*bytes),
            size(*most)
        ),
        FileAtHead::SymbolicLink { target } => format!("It is a symbolic link to {target}."),
        FileAtHead::Submodule { commit } => {
            format!("It is a submodule, another repository at the commit {commit}.")
        }
    }
}

/// Why nobody says what is in a file.
pub fn not_read(why: &NotRead) -> String {
    match why {
        NotRead::Refused(ReadFileError::NoSuchFile { .. }) => {
            "The head of the change has no file there.".to_owned()
        }
        NotRead::Refused(ReadFileError::NotHeld { .. }) => {
            "Review does not have this head of the change any more.".to_owned()
        }
        NotRead::Refused(ReadFileError::NotRead { reason }) | NotRead::NotAnswered { reason } => {
            reason.clone()
        }
    }
}

/// Why a file that was read does not open whole when its lines are not those of the diff.
pub const NOT_THE_FILE: &str = "What review read is not the file that this diff is about.";

/// The letter of `stamp`, which is its key, and the word that says what it is.
pub fn stamp(stamp: &StampView) -> (&'static str, &'static str) {
    kind(stamp.kind)
}

/// The same for a stamp of `kind`. Words alone have none.
pub fn kind(kind: Option<StampKind>) -> (&'static str, &'static str) {
    match kind {
        Some(StampKind::Delete) => ("D", "Delete"),
        Some(StampKind::PutBack) => ("D", "Put back"),
        Some(StampKind::Move) => ("M", "Move"),
        Some(StampKind::Bad) => ("B", "Bad"),
        Some(StampKind::Overdone) => ("O", "Overdone"),
        Some(StampKind::Rename) => ("R", "Rename"),
        Some(StampKind::Test) => ("T", "Test"),
        Some(StampKind::Why) => ("W", "Why?"),
        Some(StampKind::ProveIt) => ("P", "Prove it"),
        Some(StampKind::Keep) => ("K", "Keep"),
        Some(StampKind::Unknown) => ("?", "Another stamp"),
        None => ("C", ""),
    }
}

/// The letter and the word of what lies in the row under the ring.
pub fn in_the_row(it: InRow) -> (&'static str, &'static str) {
    match it {
        InRow::ProveIt => kind(Some(StampKind::ProveIt)),
        InRow::TakeOff => ("U", "Take off"),
        InRow::MyWords => ("C", "My words"),
        InRow::Voice => ("V", "Voice"),
    }
}

/// What the window says when I press the right button on a stamp that the code does not have to its end.
pub(crate) fn no_ring() -> Toast {
    Toast {
        about: ToastSubject::new("stamps"),
        tone: ToastTone::Warning,
        title: "The ring did not open".to_owned(),
        reason: "The code here does not show all that this stamp is on. Show the whole file, or change the stamp in the list.".to_owned(),
        button: None,
    }
}

/// What the number of the stamps of a file says when the file is no new one, and is listed among them for these.
pub const KEPT_HERE: &str = "A stamp that was not sent keeps it here";

/// What the window says when I want to speak, until voice is built, and what I can do.
pub const NO_VOICE: &str = "Voice is not there yet";
pub const WRITE_THEM: &str = "C writes words of my own.";

/// What the field for my own words says while it is empty.
pub const MY_WORDS: &str = "My words on this";

/// What the keys do in it.
pub const KEEPS_AND_LEAVES: &str =
    "⏎ keeps them, ⇧⏎ starts a new line, esc leaves them as they were";

/// What copies my words when review did not take them.
pub const COPY_MY_WORDS: &str = "Copy my words";

/// What the window says when the field for my words closed by itself, and how the keys are commands again.
pub(crate) const FIELD_CLOSED: &str = "The field for your words closed";
pub(crate) const KEYS_WAIT_ON_THE_CODE: &str =
    "The code changed under it. The keys do nothing until you press esc.";
pub(crate) const KEYS_WAIT_IN_THE_LIST: &str =
    "The stamp in its row went or was sent. The keys do nothing until you press an arrow.";

/// What the window says when a stamp is on no place.
pub const NOT_SET: &str = "Nothing was set";

/// Why what I selected is no place for a stamp.
pub fn no_place(why: NoPlace) -> &'static str {
    match why {
        NoPlace::NoCode => "There is no code in what is selected.",
        NoPlace::SeveralFiles => {
            "A stamp is on one piece of one file, and several files are selected."
        }
        NoPlace::SeveralHunks => {
            "A stamp is on one piece of a file, and there are lines between those that are selected. \
             The whole file has them: W without a selection, or a click on its @@ row."
        }
    }
}

/// What the window says of a stamp that does not change now.
pub const IS_ON_ITS_WAY: &str = "This one is on its way";

/// What the window says when the stamp of a line is on something else than what I selected.
pub const NOT_TAKEN_OFF: &str = "Nothing was taken off";

/// Why it was not.
pub const IS_ELSEWHERE: &str =
    "The stamp here is on another part of the code. Select exactly what it is on.";

/// Why nothing was done with it.
pub fn on_its_way(path: &FilePath) -> String {
    format!(
        "What stands there in {path} goes to an agent now, so it does not change until that ended."
    )
}

/// What the window says when review did not do `does`.
pub(crate) fn not_done(does: &Does) -> &'static str {
    match does {
        Does::Stamp(_) => "The stamp was not set",
        Does::Say { .. } | Does::SayNothing { .. } => "My words were not kept",
        Does::TakeOff => "The stamp was not taken off",
        Does::AskAgain => "It was not asked again",
    }
}

/// The stamp of `thread` and where it is, as I name it: `Rename on revision.rs:12`. `sits` is where it is now, when that is
/// known.
pub(crate) fn stamp_and_place(thread: &Thread, sits: Option<&Sits>) -> String {
    let what = match &thread.comment.stamp {
        Some(stamp) => kind(Some(stamp.kind)).1,
        None => "My words",
    };
    let written = &thread.written;
    let (path, line) = match sits {
        Some(Sits::At { path, place }) => (path, place.new.or(place.old).map(|it| it.start)),
        Some(Sits::Outdated { path } | Sits::Gone { path }) => (path, None),
        Some(Sits::NotKnown) | None => {
            let lines = written.new.as_ref().or(written.old.as_ref());
            (&written.path, lines.map(|it| it.span.start))
        }
    };
    let file = path.rsplit('/').next().unwrap_or(path);
    match line {
        Some(line) => format!("{what} on {file}:{line}"),
        None => format!("{what} on {file}"),
    }
}

/// `why`, after the name of the stamp that it is about.
pub(crate) fn of_the_stamp(which: Option<String>, why: &str) -> String {
    match which {
        Some(which) => format!("{which}. {why}"),
        None => why.to_owned(),
    }
}

/// Why nothing was taken back or set again when what stands in the way passes.
pub(crate) fn not_now(goes: Goes, why: &str) -> String {
    let key = match goes {
        Goes::Back => "⌘Z",
        Goes::Again => "⇧⌘Z",
    };
    format!("{why} {key} tries it once more.")
}

/// Why nothing was taken back or set again when it is being sent.
pub(crate) const GOES_TO_AN_AGENT: &str = "It goes to an agent now, so it stays as it is.";

/// Why review did not write what I did.
pub(crate) fn not_written(why: &NotWritten) -> String {
    match why {
        NotWritten::Refused(DraftError::AnotherHead { .. }) => {
            "The change has another head since, so the code there may be another one.".to_owned()
        }
        NotWritten::Refused(DraftError::NoSuchThread { .. }) => {
            "What it was about is not in the list any more.".to_owned()
        }
        // These have a number, which I see in the list alone.
        NotWritten::Refused(DraftError::OnItsWay { .. }) => GOES_TO_AN_AGENT.to_owned(),
        NotWritten::Refused(DraftError::WasSent { .. }) => {
            "It was sent, so it does not change any more.".to_owned()
        }
        NotWritten::Refused(DraftError::NoSuchComment { .. }) => {
            "It is not on this change any more.".to_owned()
        }
        NotWritten::Refused(DraftError::NeverWent { .. }) => {
            "Review does not know that it was taken off, so it cannot come back.".to_owned()
        }
        NotWritten::Refused(DraftError::SaysAnother { .. }) => {
            "What stands there was changed since, so it stays as it is.".to_owned()
        }
        NotWritten::Refused(DraftError::NotPlaced { .. }) => {
            "Its file could not be read, so it is not known where it is now.".to_owned()
        }
        NotWritten::Refused(error) => sentence(&error.to_string()),
        NotWritten::NotAnswered { reason } => reason.clone(),
    }
}

/// What opens the list of the stamps.
pub const STAMPS: &str = "Stamps";

/// The line that those that are resolved are under.
pub const RESOLVED: &str = "Resolved";

/// What asks again for one of them.
pub const OPEN_AGAIN: &str = "Open again";

/// What sends them, and what stands before who gets them.
pub const SEND: &str = "Send";
pub const SEND_TO: &str = "To";
pub const NOBODY_TO_SEND_TO: &str = "No workspace has this change";

/// How a row of the list stands, when it is not simply there to be sent.
pub fn stands(stands: &RowStands) -> Option<String> {
    Some(match stands {
        RowStands::NotSent => return None,
        RowStands::HoldsUp => "could not be read".to_owned(),
        RowStands::OnItsWay => "on its way".to_owned(),
        RowStands::Sent => "with the agent".to_owned(),
        RowStands::Answered => ANSWERED.to_owned(),
        RowStands::ReplyNotSent => "reply not sent".to_owned(),
        RowStands::ReplyOnItsWay => "reply on its way".to_owned(),
        RowStands::ResolvedByMe => "by me".to_owned(),
        RowStands::ResolvedBy(Some(session)) => format!("by {session}"),
        RowStands::ResolvedBy(None) => "by an agent".to_owned(),
        RowStands::ResolvedItself => "by itself".to_owned(),
    })
}

/// Where the code of `row` is: its file and its lines.
pub fn place_of_a_row(row: &StampRow) -> String {
    let lines = |span: Span, side: &str| match span.count {
        0 | 1 => format!("{side}line {}", span.start),
        count => format!("{side}lines {} to {}", span.start, span.start + count - 1),
    };
    let place = match &row.place {
        RowPlace::At(place) => match (place.old, place.new) {
            (Some(old), None) => lines(old, "old "),
            (_, Some(new)) => lines(new, ""),
            (None, None) => String::new(),
        },
        RowPlace::Outdated => "its text is another one now".to_owned(),
        RowPlace::Gone => "not there any more".to_owned(),
        RowPlace::NotKnown => "its file was not read".to_owned(),
        RowPlace::DiffTooLarge => "the diff is too large".to_owned(),
    };
    format!("{}, {place}", row.path)
}

/// The number of a row, by which I and an agent name it.
pub fn number_of_a_row(row: &StampRow) -> String {
    format!("#{}", row.number)
}

/// What the window says when I want to change words that went.
pub const WAS_SENT: &str = "This one was sent";

/// Why they do not change.
pub const SENT_STAYS: &str = "The agent has it as it was. Resolve it with ⌫, and set another one.";

/// The button that opens the list at the stamp that a toast is about.
pub(crate) const SHOW_IT: &str = "Show it";

/// What the head of Changes says while `count` are on their way.
pub fn on_their_way(count: usize) -> String {
    format!(
        "{count} on {} way",
        if count == 1 { "its" } else { "their" }
    )
}

/// What stands beside a stamp that an agent answered, and on its row in the list.
pub const ANSWERED: &str = "answered";

/// How many of them wait for me.
pub fn answered(count: usize) -> String {
    format!("{count} {ANSWERED}")
}

/// Who said something under a stamp.
pub fn said_by(by: &SaidBy) -> String {
    match by {
        SaidBy::Me(stands) => match stands {
            ReplyStands::NotSent => "You, not sent".to_owned(),
            ReplyStands::OnItsWay => "You, on its way".to_owned(),
            ReplyStands::Sent { .. } => "You".to_owned(),
        },
        SaidBy::Agent(Some(name)) => name.clone(),
        SaidBy::Agent(None) => "An agent".to_owned(),
        SaidBy::Somebody => "Somebody".to_owned(),
    }
}

/// Whether a toast has to say which change it is about.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Named {
    /// It is the only one that I see.
    IsClear,
    ByItsBranch,
}

/// What a toast is called when no agent reads what I sent.
pub(crate) const NOBODY_READS: &str = "No agent reads them now";

/// What a toast is called when one message had no room for all that I sent.
pub(crate) const NO_ROOM: &str = "Not all of them had room";

/// How many wait for the next message.
pub(crate) fn wait(left: u32) -> String {
    match left {
        1 => "1 waits for the next ⇧T.".to_owned(),
        left => format!("{left} wait for the next ⇧T."),
    }
}

/// `reason`, which is about `change`.
pub(crate) fn of_change(change: &ChangeRef, named: Named, reason: String) -> String {
    match named {
        Named::IsClear => reason,
        Named::ByItsBranch => format!("{}: {reason}", change.branch),
    }
}

/// What the window says when nothing of `change` was sent, or when that is not known, and why. `behind` is what was to go
/// after it.
pub(crate) fn cannot_send(
    change: &ChangeRef,
    named: Named,
    why: &CannotSend,
    behind: Behind,
) -> (ToastTone, &'static str, String) {
    let (tone, title, reason) = not_sent(why);
    let reason = of_change(change, named, reason);
    let reason = match behind {
        Behind::Nothing => reason,
        Behind::OtherChanges => format!("{reason} The changes after it wait too."),
    };
    (tone, title, reason)
}

fn not_sent(why: &CannotSend) -> (ToastTone, &'static str, String) {
    const NOTHING: &str = "Nothing was sent";
    match why {
        CannotSend::NothingToSend => {
            let reason = "Every stamp here was sent already, or there is none.";
            (ToastTone::Warning, NOTHING, reason.to_owned())
        }
        CannotSend::OnlyKeep => {
            let reason = "Only Keep is set here, which asks an agent for nothing by itself.";
            (ToastTone::Warning, NOTHING, reason.to_owned())
        }
        CannotSend::StillRead => {
            let reason =
                "The daemon has not said yet what is on the code. Send it again in a moment.";
            (ToastTone::Warning, NOTHING, reason.to_owned())
        }
        CannotSend::NoWorkspace => {
            let reason = "No workspace has this change, so there is no agent to send it to.";
            (ToastTone::Warning, NOTHING, reason.to_owned())
        }
        CannotSend::NotTaken {
            why: NotWritten::Refused(DraftError::NotPlaced { comment }),
        } => (
            ToastTone::Failed,
            NOTHING,
            format!(
                "The file of number {comment} could not be read. Take that one off in the list, or send again later."
            ),
        ),
        CannotSend::NotTaken {
            why: NotWritten::NotAnswered { reason },
        } => (
            ToastTone::Warning,
            "They may be on their way",
            format!("{reason} ⇧T goes on with it, and the agent gets them once."),
        ),
        CannotSend::NotTaken { why } => (ToastTone::Failed, NOTHING, not_written(why)),
        CannotSend::Refused { reason } => (ToastTone::Failed, NOTHING, reason.clone()),
        CannotSend::MayBeSent { reason } => (
            ToastTone::Warning,
            "It may have been sent",
            format!("{reason} ⇧T sends the same again, and the agent gets it once."),
        ),
        CannotSend::NotEnded { why } => (
            ToastTone::Warning,
            "It is still shown as on its way",
            format!(
                "The mail has it, and review was not told. ⇧T does that, and sends nothing twice. {}",
                not_written(why)
            ),
        ),
    }
}

/// What the window says when the file of a stamp is not one of the change any more.
pub(crate) fn no_code_of_it(path: &FilePath) -> Toast {
    Toast {
        about: ToastSubject::new("stamps"),
        tone: ToastTone::Warning,
        title: "Its code is not here any more".to_owned(),
        reason: format!("{path} is no file of this change now."),
        button: None,
    }
}

/// `text` as a sentence of its own.
fn sentence(text: &str) -> String {
    let mut characters = text.chars();
    let first = characters.next().map(char::to_uppercase);
    let first = first.into_iter().flatten();
    first.chain(characters).chain(['.']).collect()
}

/// A size as somebody says it: `812 bytes`, `4.0 MiB`.
fn size(bytes: u64) -> String {
    const KIB: f64 = 1024.;
    let of = |unit: f64| bytes as f64 / unit;
    match bytes {
        0..1024 => format!("{bytes} bytes"),
        1024..1_048_576 => format!("{:.1} KiB", of(KIB)),
        _ => format!("{:.1} MiB", of(KIB * KIB)),
    }
}

/// The header of a hunk in one column, as a patch writes it: `@@ -38,14 +38,32 @@ impl Stream`.
pub fn hunk(hunk: &HunkView) -> String {
    let (old, new) = (lines(hunk.old), lines(hunk.new));
    in_section(format!("@@ -{old} +{new} @@"), &hunk.section)
}

/// The header of a hunk over its old side, in two columns: `@@ -38,14 @@`.
pub fn hunk_old(hunk: &HunkView) -> String {
    format!("@@ -{} @@", lines(hunk.old))
}

/// The header of a hunk over its new side, in two columns: `@@ +38,32 @@ impl Stream`.
pub fn hunk_new(hunk: &HunkView) -> String {
    in_section(format!("@@ +{} @@", lines(hunk.new)), &hunk.section)
}

fn lines(range: LineRange) -> String {
    format!("{},{}", range.start, range.count)
}

fn in_section(header: String, section: &str) -> String {
    if section.is_empty() {
        header
    } else {
        format!("{header} {section}")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_commits_that_want_a_login_of_git_say_so() {
        let wants_a_login = |why| unavailable(why).contains("login");
        assert!(wants_a_login(FetchFailure::NoLogin));
        assert!(!wants_a_login(FetchFailure::Unreachable));
        // A forge that answers git with a 404 was reached.
        assert!(
            unavailable(FetchFailure::Unreachable)
                .contains("does not let git read this repository")
        );
    }

    #[test]
    fn the_header_of_a_hunk_is_written_as_a_patch_writes_it_and_once_for_each_side() {
        let in_a_function = HunkView {
            old: LineRange {
                start: 38,
                count: 14,
            },
            new: LineRange {
                start: 38,
                count: 32,
            },
            section: "impl Stream".to_owned(),
            rows: Vec::new(),
        };

        assert_eq!(hunk(&in_a_function), "@@ -38,14 +38,32 @@ impl Stream");
        assert_eq!(hunk_old(&in_a_function), "@@ -38,14 @@");
        assert_eq!(hunk_new(&in_a_function), "@@ +38,32 @@ impl Stream");
    }

    #[test]
    fn the_header_of_a_hunk_that_is_in_nothing_ends_at_its_ranges() {
        let at_the_top = HunkView {
            old: LineRange { start: 1, count: 6 },
            new: LineRange { start: 1, count: 7 },
            section: String::new(),
            rows: Vec::new(),
        };

        assert_eq!(hunk(&at_the_top), "@@ -1,6 +1,7 @@");
        assert_eq!(hunk_new(&at_the_top), "@@ +1,7 @@");
    }

    #[test]
    fn a_pull_request_is_called_with_the_code_of_its_repository_and_says_whose_it_is_and_where_it_goes()
     {
        let code: RepositoryCode = "w".parse().unwrap();
        assert_eq!(reference(Some(&code), 12), "w#12");
        assert_eq!(reference(None, 12), "#12");

        let said = |author, base| by_whom_and_into(author, base);
        assert_eq!(said(None, None), None);
        assert_eq!(said(Some("robin"), None).as_deref(), Some("by robin"));
        assert_eq!(
            said(Some("robin"), Some("release/2")).as_deref(),
            Some("by robin into release/2")
        );
    }

    #[test]
    fn a_change_with_a_pull_request_says_in_words_that_its_files_are_the_ones_of_its_checkout() {
        let without = About::NoPullRequest {
            base: Some("main".to_owned()),
        };
        let with = About::PullRequest {
            number: 12,
            title: "Links".to_owned(),
            draft: false,
            author: None,
            base: None,
            checks: None,
        };
        assert_eq!(compared_with("main"), "against main");
        assert_eq!(as_of(&without, "14:02"), "as of 14:02");
        assert_eq!(as_of(&with, "14:02"), "what is here, as of 14:02");
    }

    #[test]
    fn the_whole_line_of_a_head_has_each_part_that_a_narrow_window_leaves_out() {
        let of = |about| ChangeHead {
            change: ChangeRef {
                repository: "example.com/acme/widgets".parse().unwrap(),
                branch: "feature/links".to_owned(),
            },
            repository: Some("widgets".to_owned()),
            code: Some("w".parse().unwrap()),
            about,
            fetched_at: None,
        };
        let without = of(About::NoPullRequest {
            base: Some("main".to_owned()),
        });
        let with = of(About::PullRequest {
            number: 12,
            title: "Links".to_owned(),
            draft: true,
            author: Some("robin".to_owned()),
            base: None,
            checks: Some(ChecksMark::Passed),
        });

        assert_eq!(
            whole_line(&without, Some("14:02")),
            "widgets · no pull request · feature/links · against main · as of 14:02"
        );
        assert_eq!(
            whole_line(&with, None),
            "widgets · w#12 · Links · by robin · draft · checks passed"
        );
        assert_eq!(
            whole_line(&of(About::NotSaid), None),
            "widgets · feature/links"
        );
    }

    #[test]
    fn files_and_their_lines_are_counted() {
        assert_eq!(files(1), "1 file");
        assert_eq!(files(14), "14 files");
        assert_eq!(added(86), "+86");
        assert_eq!(removed(12), "−12");
    }

    #[test]
    fn a_file_says_what_became_of_it_unless_it_is_where_and_what_it_was() {
        let from = || "src/hello.rs".to_owned();

        assert_eq!(file_status(&FileStatus::Modified), None);
        assert_eq!(file_status(&FileStatus::Added).as_deref(), Some("new file"));
        assert_eq!(
            file_status(&FileStatus::Deleted).as_deref(),
            Some("deleted")
        );
        assert_eq!(
            file_status(&FileStatus::Renamed { from: from() }).as_deref(),
            Some("moved from src/hello.rs")
        );
        assert_eq!(
            file_status(&FileStatus::Copied { from: from() }).as_deref(),
            Some("copied from src/hello.rs")
        );
    }

    #[test]
    fn the_window_says_why_it_shows_no_files() {
        let said = [
            ChangeView::NoSelection,
            ChangeView::NoBranch,
            ChangeView::Waiting,
            ChangeView::NoPullRequest,
            ChangeView::NoBase,
            ChangeView::Fetching,
            ChangeView::TooLarge,
            ChangeView::Unavailable(FetchFailure::Unreachable),
            ChangeView::Unreadable,
        ]
        .map(|change| no_files(&change, Connection::Live).map(|(line, _)| line));

        assert_eq!(
            said,
            [
                Some("Nothing selected"),
                Some("No branch"),
                Some("No diff yet"),
                Some("No pull request"),
                Some("Nothing to compare with"),
                Some("Fetching"),
                Some("No diff"),
                Some("No diff"),
                Some("No diff"),
            ]
        );
    }

    #[test]
    fn a_change_that_review_said_nothing_of_says_how_its_stream_stands() {
        let waiting = |stream| no_files(&ChangeView::Waiting, stream).map(|(line, _)| line);

        assert_eq!(waiting(Connection::Connecting), Some("No diff yet"));
        assert_eq!(waiting(Connection::NoDaemon), Some("No daemon"));
        assert_eq!(waiting(Connection::NotServed), Some("Not served"));
        assert_eq!(waiting(Connection::NotKnown), Some("Not known"));
        // A change whose files are said shows them, however its stream stands since.
        assert_eq!(
            no_files(&ChangeView::Fetching, Connection::NoDaemon).map(|(line, _)| line),
            Some("Fetching")
        );
    }

    #[test]
    fn commits_that_cannot_be_fetched_say_why_each_in_its_own_words() {
        let reasons = [
            FetchFailure::Unreachable,
            FetchFailure::NoLogin,
            FetchFailure::RefNotFound,
            FetchFailure::HeadNotFound,
            FetchFailure::NotConfigured,
            FetchFailure::NoMergeBase,
            FetchFailure::Failed,
            FetchFailure::SwitchedOff,
        ];

        let said: std::collections::BTreeSet<&str> = reasons.into_iter().map(unavailable).collect();

        assert_eq!(said.len(), reasons.len());
    }
}
