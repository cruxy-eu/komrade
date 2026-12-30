//! What the state does with how I stand with the files: which of them it lists, and what I mark.

use std::sync::Arc;

use komrade_hq_shell::{ChangeRef, FilePath, Toast, ToastSubject, ToastTone};
use komrade_review_api::{MarkMoves, MarkRead, MarkSeen, MarkViewed, UnmarkViewed};

use super::{ChangeEvent, ChangeState, Held, HeldFiles, Jumping};
use crate::files::{Files, Listings, below};
use crate::marking::{Answered, ChangeMark, NotMarked};
use crate::options::OpensOn;
use crate::since::{
    Goes, Known, KnownOf, MarksNote, MarksView, MyFile, Narrowing, Shows, WhyAllNew, new_files,
};
use crate::tree::TreeRow;
use crate::undoing::{InTheWay, MarkWas};
use crate::view::ChangeView;
use crate::words;

/// What was listed before something was said of the files, and the file that I was at.
#[derive(Debug, Clone)]
pub(super) struct Before {
    pub(super) shows: Shows,
    pub(super) file: Option<(ChangeRef, FilePath)>,
}

impl ChangeState {
    /// Which files of the shown row are listed now.
    pub(super) fn shows(&self) -> Shows {
        self.narrowing.shows(&self.known())
    }

    pub(super) fn before(&self) -> Before {
        Before {
            shows: self.shows(),
            file: self.file_here(),
        }
    }

    /// The files of the changes of the shown row, for those that have some.
    fn listings(&self) -> impl Iterator<Item = (&ChangeRef, &Listings)> {
        let changes = self.subject.changes().iter();
        changes.filter_map(|change| Some((change, self.listings_of(change)?)))
    }

    fn listings_of(&self, change: &ChangeRef) -> Option<&Listings> {
        self.held.get(change)?.listings().ok()
    }

    fn known(&self) -> Vec<KnownOf> {
        let of = |(_, files): (&ChangeRef, &Listings)| KnownOf {
            known: files.marks().known(),
            files: files.as_shown(Shows::All).count(),
        };
        self.listings().map(of).collect()
    }

    /// The row was opened, on the files that I chose. When those are the new ones and it is known already which are, it opens
    /// on the first one of them.
    pub(super) fn open_on_its_files(&mut self) {
        self.narrowing = Narrowing::opening_on(match self.options.opens_on {
            OpensOn::SinceMyLastLook | OpensOn::Overview => Shows::New,
            OpensOn::AllFiles => Shows::All,
        });
        let known = self.known();
        let my_file = self.my_file(None);
        match self.narrowing.learns(Shows::All, &known, my_file) {
            Goes::ToTheFirstNew => self.come_to_the_first_new(),
            Goes::Nowhere => {}
        }
    }

    /// The files of the shown row were said again, or how I stand with them, or its changes are other ones. I stay at the
    /// file that I was at `before`.
    pub(super) fn renew_the_list(&mut self, before: &Before, jumping: Jumping) {
        let known = self.known();
        let my_file = self.my_file(before.file.as_ref());
        match self.narrowing.learns(before.shows, &known, my_file) {
            Goes::ToTheFirstNew => {
                self.come_to_the_first_new();
                self.renew(match self.shows() {
                    Shows::New => Jumping::ToTheFile,
                    Shows::All => jumping,
                });
            }
            Goes::Nowhere => self.renew(jumping),
        }
    }

    /// Makes the first new file of the change I am at the one I am at. Another repository of the row may have the new files,
    /// and I chose this one: every file is listed then.
    fn come_to_the_first_new(&mut self) {
        let here = self.on.as_ref().and_then(|on| self.listings_of(on));
        let first = here.and_then(|files| Some((files.as_shown(Shows::New), files.first_new()?)));
        match first {
            // The code starts at the head of the change, and not at that of the file.
            Some((_, 0)) => self.file = None,
            Some((new, first)) => {
                let file = new.file(first);
                self.file = file.map(|file| file.view.path_in_repository.clone());
            }
            None => self.narrowing.want(Shows::All),
        }
    }

    /// How `file`, the one that I am at, stands with the new ones, as they are known now.
    fn my_file(&self, file: Option<&(ChangeRef, FilePath)>) -> MyFile {
        let here = self.on.as_ref().and_then(|on| self.held.get(on));
        if here.is_none_or(Held::is_to_be_said) {
            return MyFile::NotSaid;
        }
        let of_the_row = file.filter(|(change, _)| self.subject.changes().contains(change));
        let files = of_the_row.and_then(|(change, path)| Some((self.listings_of(change)?, path)));
        let Some((files, path)) = files else {
            return MyFile::Nowhere;
        };
        let is_listed = |shows| files.as_shown(shows).position_of(path).is_some();
        match (is_listed(Shows::New), is_listed(Shows::All)) {
            (true, _) => MyFile::AmongTheNew,
            (false, true) => MyFile::NotAmongTheNew,
            (false, false) => MyFile::Nowhere,
        }
    }

    /// Lists the files among the new ones that have something of mine that was not sent. Whether that is another list.
    pub(super) fn list_what_was_not_sent(&mut self) -> bool {
        let mut is_another = false;
        for change in self.subject.changes() {
            let paths = self.stamping.not_sent_on(change);
            if let Some(held) = self.held.get_mut(change) {
                is_another |= held.has_unsent(&paths);
            }
        }
        is_another
    }

    /// The file I am at: its change, and its path in the repository of that one.
    fn file_here(&self) -> Option<(ChangeRef, FilePath)> {
        let ChangeView::Files(files) = &self.view else {
            return None;
        };
        let TreeRow::File(file) = files.tree.rows.get(files.at?)? else {
            return None;
        };
        Some((self.on.clone()?, file.path_in_repository.clone()))
    }

    /// Lists the new files, or every one.
    pub(super) fn list(&mut self, shows: Shows) {
        let was = self.shows();
        self.narrowing.want(shows);
        if self.shows() == was {
            return;
        }
        self.renew(Jumping::Stays);
        // The repository I was in may have no new file.
        let is_nowhere = matches!(&self.view, ChangeView::Files(files) if files.at.is_none());
        let first = self.shown().and_then(|read| read.file(0));
        if let Some(path) = first.map(|file| file.view.path.clone())
            && is_nowhere
        {
            self.go_to(path, Jumping::ToTheFile);
        }
    }

    /// Lists every file when the one at `path` is not among the new ones, so I can go to it.
    pub(super) fn list_the_file(&mut self, path: &FilePath) {
        let is_there = |read: &Arc<crate::files::ReadFiles>| read.position_of(path).is_some();
        if !self.shown.as_ref().is_some_and(is_there) && self.all.as_ref().is_some_and(is_there) {
            self.list(Shows::All);
        }
    }

    /// I have seen the change I am at, as it is on the screen. Review is told also when nothing of it is new: what I saw
    /// last may be an earlier head all the same.
    pub(super) fn mark_seen(&mut self) -> Option<()> {
        let on = self.on.as_ref()?;
        let HeldFiles::At {
            head, base, files, ..
        } = &self.held.get(on)?.files
        else {
            return None;
        };
        if matches!(files, Files::Unreadable) {
            return None;
        }
        let ChangeRef { repository, branch } = on.clone();
        let seen = ChangeMark::Seen(MarkSeen {
            repository: repository.clone(),
            branch: branch.clone(),
            head: head.clone(),
            base: base.clone(),
        });
        // I have read as much. Review is asked also when the change counts as read: what the stream said last may be from
        // before an undo of mine. It leaves a mark that is past what I saw.
        let read = ChangeMark::Read(MarkRead {
            repository,
            branch,
            head: head.clone(),
            moves: MarkMoves::Forward,
        });
        self.marking.push(seen, Some(read), None);
        Some(())
    }

    /// The file I am at is viewed as it is on the screen, or no longer when it was.
    pub(super) fn toggle_viewed(&mut self) -> Option<()> {
        let (change, path) = self.file_here()?;
        self.toggle_viewed_of(&change, &path)
    }

    /// The same for the file at `path` in the tree.
    pub(super) fn toggle_viewed_at(&mut self, path: &FilePath) -> Option<()> {
        let read = self.shown()?;
        let (change, path) = self.in_its_repository(read, read.position_of(path)?)?;
        self.toggle_viewed_of(&change, &path)
    }

    fn toggle_viewed_of(&mut self, change: &ChangeRef, path: &FilePath) -> Option<()> {
        let HeldFiles::At { head, base, .. } = &self.held.get(change)?.files else {
            return None;
        };
        let read = self.listings_of(change)?.as_shown(Shows::All);
        let is_viewed = read.file(read.position_of(path)?)?.view.stands.is_viewed;
        let is_viewed = self
            .marking
            .will_be_viewed(change, path)
            .unwrap_or(is_viewed);
        let (repository, branch) = (change.repository.clone(), change.branch.clone());
        let viewed = MarkViewed {
            repository: repository.clone(),
            branch: branch.clone(),
            head: head.clone(),
            base: base.clone(),
            path: path.to_string(),
        };
        match is_viewed {
            true => {
                let not_viewed = ChangeMark::NotViewed(UnmarkViewed {
                    repository,
                    branch,
                    path: path.to_string(),
                });
                self.marking.push(not_viewed, None, Some(viewed));
            }
            false => self.marking.push(ChangeMark::Viewed(viewed), None, None),
        }
        Some(())
    }

    /// What the window says of the mark that review did or did not set.
    pub(super) fn was_marked(
        &mut self,
        asked: Option<&Answered>,
        answer: Result<MarkWas, NotMarked>,
    ) -> ChangeEvent {
        let history = asked.and_then(|it| it.history);
        let stands = history.zip(answer.as_ref().err());
        let stands =
            stands.map(|(history, why)| self.refusals.of_marking(history, why, &self.gone));
        if let Some(history) = history {
            self.refusals.marked(history, answer.as_ref().map(|_| ()));
        }
        let about = ToastSubject::new("marks");
        match answer {
            Ok(_) => ChangeEvent::Unsay(about),
            Err(why) => ChangeEvent::Say(Toast {
                about,
                tone: ToastTone::Failed,
                title: words::nothing_marked(asked).to_owned(),
                reason: {
                    let reason = words::not_marked(&why);
                    match (history, stands) {
                        (Some(history), Some(InTheWay::ForNow)) => {
                            words::not_now(history.goes, &reason)
                        }
                        (Some(_), Some(InTheWay::ForGood) | None) | (None, _) => reason,
                    }
                },
                button: None,
            }),
        }
    }

    /// How I stand with the files of the shown row, over the list of the ones that changed.
    pub(super) fn marks_view(&self) -> Option<MarksView> {
        let all = self.all.as_ref().filter(|all| all.count() > 0)?;
        let known = self.known();
        let is_lost = |of: &KnownOf| of.known == Known::AllNew(WhyAllNew::Lost);
        let is_seen = |of: &KnownOf| of.known == Known::New(0);
        let is_in_folders = all.is_in_folders();
        let names = super::names(self.subject.changes());
        let changes = self.subject.changes().iter().zip(&names);
        let left = changes.filter_map(|(change, name)| {
            let left = self.listings_of(change)?.marks().left().iter();
            Some(left.map(move |path| match is_in_folders {
                true => below(name, path),
                false => path.clone(),
            }))
        });
        let left: Vec<FilePath> = left.flatten().collect();
        Some(MarksView {
            viewed: all.viewed(),
            files: all.count(),
            new: new_files(&known),
            shows: self.shows(),
            note: match () {
                () if known.iter().any(is_lost) => Some(MarksNote::Lost),
                () if left.is_empty() && known.iter().all(is_seen) => Some(MarksNote::NothingNew),
                () => None,
            },
            left,
        })
    }
}
