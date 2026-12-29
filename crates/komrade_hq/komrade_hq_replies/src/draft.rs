//! What I have for a message and did not send, or do not know to be sent.

use std::collections::BTreeMap;
use std::sync::Arc;

use komrade_hq_shell::Timestamp;
use komrade_kernel::MessageId;
use komrade_walkie_talkie_api::MailText;

/// Which reply of this window it is. The app makes the ID of the request of it, with a beginning that no other window has.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, PartialOrd, Ord)]
pub struct RequestNumber(pub(crate) u64);

impl RequestNumber {
    pub fn as_u64(self) -> u64 {
        self.0
    }
}

/// One of the answers that a question offers.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChosenOption {
    /// Its number in the question, from 1.
    pub number: usize,
    pub says: MailText,
}

/// How a draft stands.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub enum Standing {
    #[default]
    Writing,
    /// The daemon was asked to send it. Nothing in it changes until it answers.
    Sending,
    /// No answer came. Nothing in it changes until one does, and the same request goes out again by itself.
    MayBeSent { reason: String },
    /// It was not sent, and is as I left it.
    NotSent { reason: String },
    /// It was sent, and the daemon cannot read it any more. What it was stays here until I let go of it, and is not sent
    /// again.
    Damaged { reason: String },
}

/// What I have for one message.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Draft {
    pub option: Option<ChosenOption>,
    /// The option that I had chosen when its question did not wait any more, while there are words that went with it.
    pub went: Option<ChosenOption>,
    /// What I wrote, which may be nothing.
    pub words: MailText,
    pub standing: Standing,
    pub(crate) sending: Option<Sending>,
}

/// A request that is not known to be done.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Sending {
    pub(crate) request: RequestNumber,
    pub(crate) body: MailText,
    /// Whether it went to a question that waited for me.
    pub(crate) waited: bool,
    /// When it goes out again. Missing while an answer may come.
    pub(crate) again_at: Option<Timestamp>,
}

impl Default for Draft {
    fn default() -> Self {
        Self {
            option: None,
            went: None,
            words: MailText::new(""),
            standing: Standing::Writing,
            sending: None,
        }
    }
}

impl Draft {
    /// Whether there is nothing to send.
    pub fn is_empty(&self) -> bool {
        self.option.is_none() && self.words.as_str().trim().is_empty()
    }

    /// Whether nothing in it changes now, because it is on its way, or was sent or may be.
    pub fn is_closed(&self) -> bool {
        match self.standing {
            Standing::Sending | Standing::MayBeSent { .. } | Standing::Damaged { .. } => true,
            Standing::Writing | Standing::NotSent { .. } => false,
        }
    }

    /// Whether I can [let go](crate::ReplyCommand::LetGo) of it: it was sent or may be, and nobody can say more now.
    pub fn can_be_let_go_of(&self) -> bool {
        match self.standing {
            Standing::MayBeSent { .. } | Standing::Damaged { .. } => true,
            Standing::Writing | Standing::Sending | Standing::NotSent { .. } => false,
        }
    }

    /// The one body that a reply has: the option, and what I wrote under it.
    pub fn body(&self) -> MailText {
        let words = self.words.as_str().trim();
        let option = self.option.as_ref().map(|it| it.says.as_str());
        let parts = option
            .into_iter()
            .chain((!words.is_empty()).then_some(words));
        MailText::new(parts.collect::<Vec<_>>().join("\n\n"))
    }
}

/// What I have for each message. It is cheap to clone.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Drafts(pub(crate) Arc<BTreeMap<MessageId, Draft>>);

impl Drafts {
    pub fn of(&self, message: &MessageId) -> Option<&Draft> {
        self.0.get(message)
    }
}
