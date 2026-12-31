//! How I stand with the files of a change: which are new since my last look, by which lines, and which I viewed.
//!
//! Review works it out. It says it with the files, and again on its own whenever it changes.

use std::collections::BTreeSet;

use komrade_hq_shell::FilePath;
use komrade_review_api::{FileMarks, FileSince, LineRange, SinceSeen};
use komrade_review_diff::LineKind;

/// Which files of a change are listed, and shown in the code of every file.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Shows {
    /// The ones that are new since my last look, and those with something of mine that was not sent.
    #[default]
    New,
    All,
}

impl Shows {
    /// Whether a file comes into the list when I write something on it that is not sent.
    pub(crate) fn takes_in_what_was_not_sent(self) -> bool {
        match self {
            Self::New => true,
            Self::All => false,
        }
    }

    /// The other one.
    pub(crate) fn toggled(self) -> Self {
        match self {
            Self::New => Self::All,
            Self::All => Self::New,
        }
    }
}

/// The lines of one file that are new since my last look.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct NewLines {
    /// By their numbers in the file after the change, and in their order.
    added: Vec<LineRange>,
    /// By their numbers in the file before it.
    removed: Vec<LineRange>,
}

impl NewLines {
    /// Whether the line `number` of its side is one of them, as a line of `kind`.
    pub(crate) fn have(&self, kind: LineKind, number: u32) -> bool {
        let runs = match kind {
            LineKind::Added => &self.added,
            LineKind::Removed => &self.removed,
            LineKind::Context => return false,
        };
        let after = runs.partition_point(|run| run.start <= number);
        let run = after.checked_sub(1).and_then(|at| runs.get(at));
        run.is_some_and(|run| number - run.start < run.count)
    }
}

/// How I stand with one file.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct FileStands {
    /// Whether it is told apart from the others as new since my last look.
    pub is_new: bool,
    /// Whether I viewed it as it is now.
    pub is_viewed: bool,
    /// Whether it is no new one, and is listed among them for what I did not send of it.
    pub is_kept: bool,
}

/// Where a file is among the new ones: `2 of 3 new`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct NthNew {
    pub nth: usize,
    pub of: usize,
}

/// How far it is known which files of a change are new.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Known {
    /// It is being worked out, or there are no files.
    NotYet,
    /// All of them are: there is nothing to tell apart.
    AllNew(WhyAllNew),
    /// This many are.
    New(usize),
}

/// Why everything in a change is new.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WhyAllNew {
    /// I have not seen the change.
    NeverSeen,
    /// I have, and review's clone lost what I saw.
    Lost,
}

/// How I stand with the files of a change at one head, by where each is among them.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Marks {
    known: Known,
    /// The new lines of each file, and none for one that is not new. Empty while nothing is told apart.
    news: Vec<Option<NewLines>>,
    viewed: BTreeSet<String>,
    /// The files that the change touched when I saw it, and does not touch now.
    left: Vec<FilePath>,
}

impl Marks {
    pub(crate) fn of(marks: FileMarks) -> Self {
        let (known, news, left) = match marks.since {
            SinceSeen::NeverSeen => (Known::AllNew(WhyAllNew::NeverSeen), Vec::new(), Vec::new()),
            SinceSeen::Lost => (Known::AllNew(WhyAllNew::Lost), Vec::new(), Vec::new()),
            SinceSeen::Comparing => (Known::NotYet, Vec::new(), Vec::new()),
            SinceSeen::Compared { files, left } => {
                let news: Vec<_> = files.into_iter().map(new_lines).collect();
                let new = news.iter().flatten().count();
                (Known::New(new), news, left)
            }
        };
        Self {
            known,
            news,
            viewed: marks.viewed.into_iter().collect(),
            left: left.into_iter().map(FilePath::new).collect(),
        }
    }

    pub(crate) fn known(&self) -> Known {
        self.known
    }

    /// The new lines of the file `file`, when it is told apart as new.
    pub(crate) fn news_of(&self, file: usize) -> Option<&NewLines> {
        self.news.get(file)?.as_ref()
    }

    /// Whether the file `file` is listed while only the new ones are.
    pub(crate) fn is_new(&self, file: usize) -> bool {
        match self.known {
            Known::NotYet | Known::AllNew(_) => true,
            Known::New(_) => self.news_of(file).is_some(),
        }
    }

    /// How I stand with the file `file`, which is at `path`.
    pub(crate) fn of_file(&self, file: usize, path: &str) -> FileStands {
        FileStands {
            is_new: self.news_of(file).is_some(),
            is_viewed: self.viewed.contains(path),
            is_kept: false,
        }
    }

    pub(crate) fn left(&self) -> &[FilePath] {
        &self.left
    }
}

fn new_lines(file: FileSince) -> Option<NewLines> {
    match file {
        FileSince::Same => None,
        FileSince::New { added, removed } => Some(NewLines { added, removed }),
    }
}

/// How I stand with the files of a row, over the list of the ones that changed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MarksView {
    /// How many of its files I viewed as they are now.
    pub viewed: usize,
    pub files: usize,
    /// How many files are new, when that tells them apart from others: only then can either be listed.
    pub new: Option<usize>,
    pub shows: Shows,
    pub note: Option<MarksNote>,
    /// The files that a change of the row touched when I saw it, and does not touch now.
    pub left: Vec<FilePath>,
}

/// Why no file is told apart as new, when that needs a word.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MarksNote {
    /// I have seen all of it.
    NothingNew,
    /// Review's clone lost what I saw, so all of it counts as new.
    Lost,
}

/// Which files of the shown row are listed.
///
/// The files are there before it is known which are new. The list narrows to those by itself only while I did nothing
/// among the files, and it never takes the file away that I am at.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) struct Narrowing {
    wanted: Shows,
    since_it_opened: SinceItOpened,
}

/// What happened among the files of the row since it opened.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
enum SinceItOpened {
    /// It is still to be said which of them are new, and I did nothing.
    #[default]
    Waiting,
    /// It was said once, and I did nothing.
    Known,
    IDidSomething,
}

/// Where the code goes once the list is another one.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Goes {
    ToTheFirstNew,
    Nowhere,
}

/// How the file I am at stands with the new ones, as they are known now.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum MyFile {
    /// It is listed among them.
    AmongTheNew,
    /// Only the list of every file has it.
    NotAmongTheNew,
    /// I am at none, or it is gone from the change.
    Nowhere,
    /// The files of the change I am at are still to be said.
    NotSaid,
}

/// What is known of the files of one change of the row, and how many it has.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct KnownOf {
    pub(crate) known: Known,
    pub(crate) files: usize,
}

impl Narrowing {
    /// A row opens, and `wanted` are the files that I want of it.
    pub(crate) fn opening_on(wanted: Shows) -> Self {
        Self {
            wanted,
            since_it_opened: SinceItOpened::Waiting,
        }
    }

    /// I did something among the files.
    pub(crate) fn did_something(&mut self) {
        self.since_it_opened = SinceItOpened::IDidSomething;
    }

    /// I want `shows` listed.
    pub(crate) fn want(&mut self, shows: Shows) {
        self.wanted = shows;
        self.did_something();
    }

    /// Whether I did nothing among the files yet.
    pub(crate) fn did_nothing(self) -> bool {
        match self.since_it_opened {
            SinceItOpened::Waiting | SinceItOpened::Known => true,
            SinceItOpened::IDidSomething => false,
        }
    }

    /// Whether the code goes to the first new file by itself once that is known.
    fn goes_by_itself(self) -> bool {
        match (self.wanted, self.since_it_opened) {
            (Shows::New, SinceItOpened::Waiting) => true,
            (Shows::New, SinceItOpened::Known | SinceItOpened::IDidSomething) | (Shows::All, _) => {
                false
            }
        }
    }

    /// What is listed: the new files while I want those and some files are told apart from the others.
    pub(crate) fn shows(self, changes: &[KnownOf]) -> Shows {
        match new_files(changes) {
            Some(_) => self.wanted,
            None => Shows::All,
        }
    }

    /// The files were said again, or how I stand with them, or the row has other changes. The list `was` this one before.
    pub(crate) fn learns(&mut self, was: Shows, changes: &[KnownOf], my_file: MyFile) -> Goes {
        let goes_by_itself = self.goes_by_itself() && my_file != MyFile::NotSaid;
        let is_known = |of: &KnownOf| of.known != Known::NotYet;
        if goes_by_itself && !changes.is_empty() && changes.iter().all(is_known) {
            self.since_it_opened = SinceItOpened::Known;
        }
        match self.shows(changes) {
            Shows::All => return Goes::Nowhere,
            Shows::New => {}
        }
        if goes_by_itself {
            return Goes::ToTheFirstNew;
        }
        match (my_file, was, self.since_it_opened) {
            // What I am at stays in the list.
            (MyFile::NotAmongTheNew, _, _) | (_, Shows::All, SinceItOpened::IDidSomething) => {
                self.wanted = Shows::All;
            }
            (
                MyFile::AmongTheNew | MyFile::Nowhere | MyFile::NotSaid,
                Shows::All,
                SinceItOpened::Waiting | SinceItOpened::Known,
            )
            | (MyFile::AmongTheNew | MyFile::Nowhere | MyFile::NotSaid, Shows::New, _) => {}
        }
        Goes::Nowhere
    }
}

/// How many files of `changes` are new, when some are and others are not. None while that is not known of one of them.
pub(crate) fn new_files(changes: &[KnownOf]) -> Option<usize> {
    let mut new = 0;
    for change in changes {
        new += match change.known {
            Known::NotYet => return None,
            Known::AllNew(_) => change.files,
            Known::New(new) => new,
        };
    }
    let files: usize = changes.iter().map(|change| change.files).sum();
    (0 < new && new < files).then_some(new)
}

#[cfg(test)]
mod tests {
    use super::*;

    const COMPARING: [KnownOf; 1] = [KnownOf {
        known: Known::NotYet,
        files: 5,
    }];
    const TWO_OF_FIVE: [KnownOf; 1] = [KnownOf {
        known: Known::New(2),
        files: 5,
    }];
    const NOTHING_NEW: [KnownOf; 1] = [KnownOf {
        known: Known::New(0),
        files: 5,
    }];

    #[test]
    fn a_change_that_i_only_opened_goes_to_its_first_new_file_once_that_is_known() {
        let mut narrowing = Narrowing::default();
        let was = narrowing.shows(&COMPARING);
        assert_eq!(was, Shows::All);

        assert_eq!(
            narrowing.learns(was, &TWO_OF_FIVE, MyFile::NotAmongTheNew),
            Goes::ToTheFirstNew
        );
        assert_eq!(narrowing.shows(&TWO_OF_FIVE), Shows::New);
    }

    #[test]
    fn once_i_did_something_the_list_never_narrows_by_itself() {
        for my_file in [
            MyFile::AmongTheNew,
            MyFile::NotAmongTheNew,
            MyFile::Nowhere,
            MyFile::NotSaid,
        ] {
            let mut narrowing = Narrowing::default();
            narrowing.did_something();
            let was = narrowing.shows(&COMPARING);
            assert_eq!(narrowing.learns(was, &TWO_OF_FIVE, my_file), Goes::Nowhere);
            assert_eq!(narrowing.shows(&TWO_OF_FIVE), Shows::All, "{my_file:?}");

            narrowing.want(Shows::New);
            assert_eq!(narrowing.shows(&TWO_OF_FIVE), Shows::New);
        }
    }

    #[test]
    fn a_push_while_i_did_nothing_leaves_me_at_my_file_and_among_the_new_ones_when_it_is_one() {
        for (my_file, shows) in [
            (MyFile::AmongTheNew, Shows::New),
            (MyFile::NotAmongTheNew, Shows::All),
        ] {
            let mut narrowing = Narrowing::default();
            narrowing.learns(Shows::All, &TWO_OF_FIVE, my_file);
            narrowing.learns(Shows::New, &COMPARING, my_file);

            assert_eq!(
                narrowing.learns(Shows::All, &TWO_OF_FIVE, my_file),
                Goes::Nowhere
            );
            assert_eq!(narrowing.shows(&TWO_OF_FIVE), shows, "{my_file:?}");
        }
    }

    #[test]
    fn a_file_that_leaves_the_new_ones_takes_every_file_with_it_and_not_me() {
        for (my_file, shows) in [
            (MyFile::AmongTheNew, Shows::New),
            (MyFile::Nowhere, Shows::New),
            (MyFile::NotAmongTheNew, Shows::All),
        ] {
            let mut narrowing = Narrowing::default();
            narrowing.want(Shows::New);
            assert_eq!(
                narrowing.learns(Shows::New, &TWO_OF_FIVE, my_file),
                Goes::Nowhere
            );
            assert_eq!(narrowing.shows(&TWO_OF_FIVE), shows, "{my_file:?}");
        }
    }

    #[test]
    fn where_it_opens_waits_for_the_files_of_the_change_i_am_at() {
        let mut narrowing = Narrowing::default();
        let goes = narrowing.learns(Shows::All, &TWO_OF_FIVE, MyFile::NotSaid);
        assert_eq!(goes, Goes::Nowhere);
        let goes = narrowing.learns(Shows::New, &TWO_OF_FIVE, MyFile::Nowhere);
        assert_eq!(goes, Goes::ToTheFirstNew);
    }

    #[test]
    fn every_file_is_listed_while_nothing_is_told_apart() {
        let all_new = |why| {
            [KnownOf {
                known: Known::AllNew(why),
                files: 5,
            }]
        };
        let five_of_five = [KnownOf {
            known: Known::New(5),
            files: 5,
        }];
        for changes in [
            COMPARING,
            NOTHING_NEW,
            five_of_five,
            all_new(WhyAllNew::NeverSeen),
            all_new(WhyAllNew::Lost),
        ] {
            assert_eq!(
                Narrowing::default().shows(&changes),
                Shows::All,
                "{changes:?}"
            );
        }
    }

    #[test]
    fn of_several_repositories_one_that_i_never_saw_is_new_whole() {
        let never_seen = KnownOf {
            known: Known::AllNew(WhyAllNew::NeverSeen),
            files: 4,
        };
        let changes = [NOTHING_NEW[0], never_seen];
        assert_eq!(new_files(&changes), Some(4));
        assert_eq!(new_files(&[never_seen, COMPARING[0]]), None);
        assert_eq!(new_files(&[never_seen]), None);
    }

    #[test]
    fn a_line_is_new_on_its_own_side_alone() {
        let run = |start, count| LineRange { start, count };
        let lines = NewLines {
            added: vec![run(3, 2), run(10, 1)],
            removed: vec![run(7, 1)],
        };
        let of = |kind| -> Vec<u32> {
            let numbers = 1..12;
            numbers.filter(|&number| lines.have(kind, number)).collect()
        };
        assert_eq!(of(LineKind::Added), [3, 4, 10]);
        assert_eq!(of(LineKind::Removed), [7]);
        assert_eq!(of(LineKind::Context), [] as [u32; 0]);
    }
}
