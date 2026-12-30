//! What I write on the code of the changes of a window: the stamps and the words that review said, what I do with them that
//! it has not answered yet, and the field for my words.
//!
//! [`ChangeState`](crate::ChangeState) holds it, and says where I am: what a stamp would be on now, and which head the code
//! is of.

use std::collections::BTreeMap;
use std::ops::Range;

use komrade_hq_shell::{ChangeRef, CopyButton, Toast, ToastSubject, ToastTone};
use komrade_review_api::{Place, Threads, WrittenText};

use crate::drafting::{Does, Drafting, Heard, Intent, NotWritten, Spot, Step, Wrote};
use crate::selection::Selection;
use crate::stamps::{self, NoPlace, StampView, Standing};
use crate::state::ChangeEvent;
use crate::view::{Acted, Code, FilesView, WordsField};
use crate::words;

/// What I write on the code of the changes of a window.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct Stamping {
    /// What I wrote on each change, as far as its stream said it.
    heard: BTreeMap<ChangeRef, Heard>,
    /// What I did that review has not answered yet.
    drafting: Drafting,
    /// The words that I write.
    writing: Option<Writing>,
    /// How many fields for my words there were: the key of the last one.
    fields: u64,
    /// How often review did not take my words.
    words_lost: u64,
    /// What I did last somewhere in the code.
    acted: Option<Acted>,
    /// The stamp that I clicked, while what I selected is what it is on.
    chosen: Option<Chosen>,
}

/// What I selected, or the marked line, as a stamp would be on it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct There {
    pub(crate) at: Spot,
    /// The rows of the code that it is on.
    pub(crate) rows: Range<usize>,
    pub(crate) selection: Selection,
}

/// My own words on a place of the code, while I write them.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Writing {
    key: u64,
    at: Spot,
    rows: Range<usize>,
    /// What I selected there. The words end with it.
    selection: Selection,
    /// The ones that were there.
    were: WrittenText,
    words: WrittenText,
}

/// A stamp that I clicked. What it is on can be less than the selection says: in one column, new lines with old ones
/// between them.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Chosen {
    /// The same rows are other lines in another file, and at another head.
    at: Spot,
}

/// Who changed what is selected.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum MovedBy {
    Me,
    /// The files are other ones.
    TheFiles,
}

impl Stamping {
    /// What the stream of `change` said that I wrote on it.
    pub(crate) fn heard(&mut self, change: &ChangeRef) -> &mut Heard {
        self.heard.entry(change.clone()).or_default()
    }

    /// The key of the field for my words, while there is one.
    pub(crate) fn field(&self) -> Option<u64> {
        self.writing.as_ref().map(|it| it.key)
    }

    /// I clicked a stamp on `place`, and `there` is what that selected.
    pub(crate) fn choose(&mut self, there: Option<There>, place: Place) {
        let is_on_both = place.old.is_some() && place.new.is_some();
        self.chosen = there.filter(|_| !is_on_both).map(|there| Chosen {
            at: Spot { place, ..there.at },
        });
    }

    /// `spot`, what `selection` selects of `code`, or what the stamp that I clicked is on, when that is what is selected.
    pub(crate) fn on_what_i_chose(&self, spot: Spot, code: &Code, selection: Selection) -> Spot {
        let is_selected = |chosen: &&Chosen| {
            let Spot {
                change,
                head,
                path,
                place,
            } = &chosen.at;
            (change, head, path) == (&spot.change, &spot.head, &spot.path)
                && stamps::selects(code, change, path, place) == Some(selection)
        };
        match self.chosen.as_ref().filter(is_selected) {
            Some(chosen) => chosen.at.clone(),
            None => spot,
        }
    }

    /// Does `does` at what I selected, or at the marked line, and brings that in sight.
    pub(crate) fn draft(
        &mut self,
        there: Result<There, NoPlace>,
        does: Does,
    ) -> Option<ChangeEvent> {
        match there {
            Ok(There { at, rows, .. }) => {
                self.acts_on(rows.start);
                self.drafting.push(Intent { at, does });
                None
            }
            Err(why) => Some(is_no_place(why)),
        }
    }

    fn acts_on(&mut self, row: usize) {
        let key = self.acted.map_or(0, |it| it.key) + 1;
        self.acted = Some(Acted { key, row });
    }

    /// Opens the field for my words on what I selected, or on the marked line, with the ones that are there.
    /// While one is open it stays, with what I typed: the palette offers this then too.
    pub(crate) fn write_words(&mut self, there: Result<There, NoPlace>) -> Option<ChangeEvent> {
        if self.writing.is_some() {
            return None;
        }
        let There {
            at,
            rows,
            selection,
        } = match there {
            Ok(there) => there,
            Err(why) => return Some(is_no_place(why)),
        };
        let threads = self.heard.get(&at.change).map(Heard::latest);
        let standing = threads.map(|it| Standing::at(it, &at.path, &at.place));
        let were = match (self.drafting.words_at(&at), standing) {
            (Some(words), _) => words.cloned(),
            (None, Some(Standing::OnItsWay)) => return Some(self.is_on_its_way(&at, None)),
            (None, Some(Standing::NotSent(it))) => {
                let words = it.thread.comment.words.as_ref();
                words.map(|words| words.text.clone())
            }
            (None, Some(Standing::Nothing | Standing::Sent(_)) | None) => None,
        };
        let were = were.unwrap_or_else(|| WrittenText::new(""));
        self.acts_on(rows.start);
        self.fields += 1;
        self.writing = Some(Writing {
            key: self.fields,
            at,
            rows,
            selection,
            words: were.clone(),
            were,
        });
        None
    }

    /// The field for them has `words` now.
    pub(crate) fn words_typed(&mut self, words: WrittenText) {
        if let Some(writing) = &mut self.writing {
            writing.words = words;
        }
    }

    /// Leaves the field, and the words as they were.
    pub(crate) fn leave_the_words(&mut self) {
        self.writing = None;
    }

    /// Keeps the words in the field, when they are others than were there.
    pub(crate) fn keep_the_words(&mut self) {
        let Some(writing) = self.writing.take() else {
            return;
        };
        let words = writing.words.as_str().trim();
        if words == writing.were.as_str().trim() {
            return;
        }
        let does = match words.is_empty() {
            true => Does::SayNothing,
            false => Does::Say(WrittenText::new(words)),
        };
        let at = writing.at;
        self.drafting.push(Intent { at, does });
    }

    /// The field for my words goes along with what it is about. When that ends, or another place comes in front, the
    /// words are kept. `there` is what I selected, while Changes is in front.
    pub(crate) fn follow_the_words(&mut self, there: Option<There>, moved_by: MovedBy) {
        let Some(writing) = &self.writing else {
            return;
        };
        let there = there.filter(|there| match moved_by {
            MovedBy::Me => there.selection == writing.selection,
            MovedBy::TheFiles => true,
        });
        let (Some(there), Some(writing)) = (there, &mut self.writing) else {
            self.keep_the_words();
            return;
        };
        writing.selection = there.selection;
        writing.at = there.at;
        writing.rows = there.rows;
    }

    /// Asks review for the next thing that I did. `head_of` says the head that the files of a change are of.
    pub(crate) fn write_on<'a>(
        &mut self,
        head_of: impl Fn(&ChangeRef) -> Option<&'a str>,
    ) -> Vec<ChangeEvent> {
        let heard = &self.heard;
        let steps = self
            .drafting
            .go_on(|change| Some((heard.get(change)?, head_of(change))));
        let said = steps.into_iter().map(|step| match step {
            Step::Ask(write) => ChangeEvent::WriteAsked(write),
            Step::IsOnItsWay(Intent { at, does }) => self.is_on_its_way(&at, Some(&does)),
            Step::Refused { does, error } => self.not_done(&does, &NotWritten::Refused(error)),
            Step::IsElsewhere => ChangeEvent::Say(Toast {
                about: about_the_stamps(),
                tone: ToastTone::Warning,
                title: words::NOT_TAKEN_OFF.to_owned(),
                reason: words::IS_ELSEWHERE.to_owned(),
                button: None,
            }),
        });
        said.collect()
    }

    /// What the window says about `does`, which was not done. Words that are nowhere else any more have a subject of their
    /// own, so nothing that is said later takes their place.
    fn about(&mut self, does: Option<&Does>) -> ToastSubject {
        match does {
            Some(Does::Say(_)) => {
                self.words_lost += 1;
                ToastSubject::new(format!("words:{}", self.words_lost))
            }
            Some(Does::Stamp(_) | Does::SayNothing | Does::TakeOff) | None => about_the_stamps(),
        }
    }

    /// Review did not do `does`.
    fn not_done(&mut self, does: &Does, why: &NotWritten) -> ChangeEvent {
        ChangeEvent::Say(Toast {
            about: self.about(Some(does)),
            tone: ToastTone::Failed,
            title: words::not_done(does).to_owned(),
            reason: words::not_written(why),
            button: copies_my_words(does),
        })
    }

    /// Nothing was done, as what stands at `at` is on its way.
    fn is_on_its_way(&mut self, at: &Spot, does: Option<&Does>) -> ChangeEvent {
        ChangeEvent::Say(Toast {
            about: self.about(does),
            tone: ToastTone::Warning,
            title: words::IS_ON_ITS_WAY.to_owned(),
            reason: words::on_its_way(&at.path),
            button: does.and_then(copies_my_words),
        })
    }

    /// Takes in what came of what review was asked for last.
    pub(crate) fn was_written(&mut self, answer: Result<Wrote, NotWritten>) -> Option<ChangeEvent> {
        let asked = self.drafting.answered()?;
        match answer {
            Ok(wrote) => {
                if let Some(heard) = self.heard.get_mut(&asked.intent.at.change) {
                    heard.answered(&asked, wrote);
                }
                Some(ChangeEvent::Unsay(about_the_stamps()))
            }
            Err(why) => Some(self.not_done(&asked.intent.does, &why)),
        }
    }

    /// Puts what I wrote on the code of `changes` into `files`, which the window shows, and the field for my words.
    pub(crate) fn show(&self, changes: &[ChangeRef], files: &mut FilesView) {
        let changes = changes.iter();
        let stamps = changes.filter_map(|change| Some((change, self.heard.get(change)?)));
        let stamps = stamps.flat_map(|(change, heard)| {
            let threads = match heard.shown() {
                Threads::Ready { threads } => threads.as_slice(),
                Threads::Loading | Threads::NotRead => &[],
            };
            let on_the_code = threads.iter();
            on_the_code.filter_map(|it| StampView::of(change, it))
        });
        let stamps: Vec<StampView> = stamps.collect();
        if *files.stamps != *stamps {
            files.stamps = stamps.into();
        }
        files.acted = self.acted;
        files.words = self.writing.as_ref().map(|writing| WordsField {
            key: writing.key,
            words: writing.words.clone(),
            rows: writing.rows.clone(),
            side: writing.selection.side(),
        });
    }
}

/// What names what the window says of the stamps.
fn about_the_stamps() -> ToastSubject {
    ToastSubject::new("stamps")
}

/// What the window says when nothing was set, as what I selected is no place for a stamp.
fn is_no_place(why: NoPlace) -> ChangeEvent {
    ChangeEvent::Say(Toast {
        about: about_the_stamps(),
        tone: ToastTone::Warning,
        title: words::NOT_SET.to_owned(),
        reason: words::no_place(why).to_owned(),
        button: None,
    })
}

/// The button that copies the words that `does` was to keep.
fn copies_my_words(does: &Does) -> Option<CopyButton> {
    match does {
        Does::Say(words) => Some(CopyButton {
            label: words::COPY_MY_WORDS,
            copies: words.as_str().to_owned(),
        }),
        Does::Stamp(_) | Does::SayNothing | Does::TakeOff => None,
    }
}
