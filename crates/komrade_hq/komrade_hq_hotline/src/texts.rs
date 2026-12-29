//! The text of each question, which my mailbox leaves out while it is full.

use std::collections::BTreeMap;

use komrade_hq_shell::Timestamp;
use komrade_kernel::MessageId;
use komrade_walkie_talkie_api::{Cut, MailText, MyMail, Waiting};

use crate::state::Text;

/// The longest text that was ever there of each question. A message never changes, so that is its beginning, or all of it.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct Texts(BTreeMap<MessageId, Held>);

#[derive(Debug, Clone, PartialEq, Eq)]
struct Held {
    /// When the question was sent: after an older archive another one may have its ID.
    sent_at: Timestamp,
    body: MailText,
    cut: Option<Cut>,
}

impl Texts {
    /// Keeps what `mine` has more of, and puts back what it has less of.
    pub(crate) fn complete(&mut self, mine: &mut MyMail) {
        for question in questions(mine) {
            let held = self.0.get(&question.message);
            let held = held.filter(|it| it.sent_at == question.sent_at);
            match held {
                // One that is not cut is whole, however short it is.
                Some(held)
                    if question.cut.is_some()
                        && held.body.as_str().len() > question.body.as_str().len() =>
                {
                    question.body = held.body.clone();
                    question.cut = held.cut;
                }
                Some(held) if held.body == question.body && held.cut == question.cut => {}
                Some(_) | None => {
                    let text = Held {
                        sent_at: question.sent_at,
                        body: question.body.clone(),
                        cut: question.cut,
                    };
                    self.0.insert(question.message.clone(), text);
                }
            }
        }
    }

    /// Has `text` be that of the question `message` of `mine`, unless there is more of it already.
    pub(crate) fn found(&mut self, message: &MessageId, text: Text, mine: &mut MyMail) {
        let question = questions(mine).find(|it| it.message == *message);
        if let Some(question) = question
            && question.cut.is_some()
            && question.body.as_str().len() < text.body.as_str().len()
        {
            question.body = text.body;
            question.cut = text.cut;
        }
        self.complete(mine);
    }

    /// Lets go of the texts of what is not in `mine`. That is for a whole mailbox alone: between two changes a question
    /// whose agent goes on is in neither list for a moment.
    pub(crate) fn keep_those_of(&mut self, mine: &mut MyMail) {
        let there: Vec<_> = questions(mine).map(|it| it.message.clone()).collect();
        self.0.retain(|message, _| there.contains(message));
    }
}

fn questions(mine: &mut MyMail) -> impl Iterator<Item = &mut Waiting> {
    let went_on = mine.went_on.iter_mut().map(|it| &mut it.question);
    mine.waits.iter_mut().chain(went_on)
}
