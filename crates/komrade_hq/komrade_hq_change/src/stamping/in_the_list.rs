//! What I do in the list of the stamps.

use komrade_hq_shell::{ChangeRef, RowId, Toast, ToastTone};
use komrade_review_api::{Stands, ThreadNow};

use super::{About, Stamping, about_the_stamps};
use crate::drafting::{Does, Intent, path_of};
use crate::list::{ListAt, ListRow, Listed, Toward};
use crate::state::ChangeEvent;
use crate::words;

impl Stamping {
    /// I clicked something in the list.
    pub(super) fn i_am_in_the_list(&mut self) {
        if let Some(listed) = &mut self.listed {
            listed.i_am_here();
        }
    }

    pub(crate) fn is_listed(&self) -> bool {
        self.listed.is_some()
    }

    /// Opens the list of what is on the changes of `row`.
    pub(crate) fn open_the_list(&mut self, row: RowId) {
        self.keep_the_words();
        self.listed = Some(Listed::new(row));
    }

    /// Closes it, and keeps the words that I write in it.
    pub(crate) fn close_the_list(&mut self) {
        self.listed = None;
    }

    /// Closes the list when it is not of `row`, the one that I see the changes of.
    pub(crate) fn stays_at(&mut self, row: Option<&RowId>) {
        if self.listed.as_ref().is_some_and(|it| Some(&it.row) != row) {
            self.close_the_list();
        }
    }

    pub(crate) fn step(&mut self, rows: &[ListRow], toward: Toward) {
        if self.writing.is_none()
            && let Some(listed) = &mut self.listed
        {
            listed.step(rows, toward);
        }
    }

    /// Goes to `at` in the list.
    pub(crate) fn be_at(&mut self, at: ListAt) {
        self.keep_the_words();
        if let Some(listed) = &mut self.listed {
            listed.be_at(at);
        }
    }

    /// Whether another row came under me in the list, so the key I press now is meant for the one that went.
    pub(crate) fn has_another_under_me(&mut self) -> bool {
        let listed = self.listed.as_mut();
        listed.is_some_and(Listed::has_another_under_me)
    }

    /// Where I am in the list.
    pub(crate) fn at_in_the_list(&self) -> Option<&ListAt> {
        self.listed.as_ref()?.at.as_ref()
    }

    /// Shows what is resolved, or hides it.
    pub(crate) fn toggle_the_resolved(&mut self) {
        if let Some(listed) = &mut self.listed {
            listed.resolved = listed.resolved.toggled();
        }
    }

    /// Takes off what I am at in the list, or resolves it. For one that is resolved it asks again.
    pub(crate) fn take_off_in_the_list(&mut self) {
        let Some((change, thread)) = self.thread_in_the_list() else {
            return;
        };
        let is_resolved = matches!(thread.thread.stands, Stands::Resolved { .. });
        let does = match is_resolved {
            true => Does::AskAgain,
            false => Does::TakeOff,
        };
        let thread = thread.thread.id;
        self.i_take_off_what_i_am_at();
        self.drafting.push(Intent::With {
            change,
            thread,
            does,
        });
    }

    fn thread_in_the_list(&self) -> Option<(ChangeRef, &ThreadNow)> {
        let ListAt::Thread { change, thread } = self.at_in_the_list()? else {
            return None;
        };
        let it = self.thread(change, *thread)?;
        Some((change.clone(), it))
    }

    /// The thread `id` of `change`.
    pub(crate) fn thread(&self, change: &ChangeRef, id: u32) -> Option<&ThreadNow> {
        let mut threads = self.threads(change)?.iter();
        threads.find(|it| it.thread.id == id)
    }

    /// Opens the field for my words in the row that I am at.
    pub(crate) fn write_in_the_list(&mut self) -> Option<ChangeEvent> {
        if self.writing.is_some() {
            return None;
        }
        let (change, it) = self.thread_in_the_list()?;
        let id = it.thread.id;
        let were = match &it.thread.stands {
            Stands::NotSent => it.thread.comment.words.as_ref().map(|it| it.text.clone()),
            Stands::OnItsWay => {
                let path = path_of(it);
                return Some(self.is_on_its_way(&path, None));
            }
            Stands::Sent { .. } | Stands::Resolved { .. } => {
                return Some(ChangeEvent::Say(Toast {
                    about: about_the_stamps(),
                    tone: ToastTone::Warning,
                    title: words::WAS_SENT.to_owned(),
                    reason: words::SENT_STAYS.to_owned(),
                    button: None,
                }));
            }
        };
        let were = match self.drafting.words_of(&change, &it.thread) {
            Some(words) => words.cloned(),
            None => were,
        };
        self.opens_the_field(About::Thread { change, thread: id }, were);
        None
    }

    /// The row that comes under me next is one that I wait for.
    pub(super) fn i_take_off_what_i_am_at(&mut self) {
        if let Some(listed) = &mut self.listed {
            listed.takes_off();
        }
    }

    /// What I took off last in the list stays there.
    pub(super) fn nothing_goes_from_the_list(&mut self) {
        if let Some(listed) = &mut self.listed {
            listed.stays();
        }
    }
}
