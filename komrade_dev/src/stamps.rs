//! What I wrote on the code of a seeded change: the login form, with a stamp for each way in which one stands.

use komrade_kernel::{RequestId, SessionId};
use komrade_review::{
    Caller, ChangeHead, ChangeId, CommentError, CommitRange, DiffAtHead, FileHash, Given, KeptDiff,
    NamedThread, NewComment, OnThePlace, PlacedAt, Places, ReviewLog, ReviewedDiff, Says,
    SendingEnded, Sits, Stamp, StampKind, Thread, Timestamp, ToSend, Verdict, Words,
};
use komrade_review_diff::{Anchor, FileSides, LineRange, Patch, Sided, Span};

/// The change that the stamps are on, as its seed has it.
pub struct Stamped<'a> {
    pub change: ChangeId,
    pub range: CommitRange,
    pub patch: &'a Patch,
    pub at: Timestamp,
}

impl Stamped<'_> {
    /// The log of the change: one comment that a session answered and resolved, one that it asks about, with my
    /// reply that was not sent, and two comments that were not. The first two are of a finished review, whose diff is
    /// `diff`.
    /// `text_of` says what a file has at the head.
    pub fn log(&self, diff: &KeptDiff, text_of: impl Fn(&str) -> String) -> ReviewLog {
        let mut log = ReviewLog::new(self.change.clone());
        let mut places = Places::new();
        let app = text_of("web/app.js");
        let page = text_of("web/login.html");
        let stamp = |kind| Says::Stamp(Stamp::from(kind));
        let words = |text| Words::new(text, Given::Typed).expect("words");

        let add = |log: &mut ReviewLog, places: &mut Places, path, text: &str, line, says| {
            let new = self.comment(path, text, line, says);
            let added = log.add(new, &OnThePlace::Nothing, places, self.at);
            added.expect("nothing is there yet").thread
        };
        let why = add(
            &mut log,
            &mut places,
            "web/app.js",
            &app,
            "event.preventDefault();",
            stamp(StampKind::Why),
        );
        let rename = add(
            &mut log,
            &mut places,
            "web/app.js",
            &app,
            "const form = render(",
            stamp(StampKind::Rename),
        );
        let said = words("Two things before this may merge.");
        let on = (self.range.clone(), ReviewedDiff::Kept(diff.state().clone()));
        let request = RequestId::new("f-made-up").expect("a request");
        let review = log.finish(request, Verdict::RequestChanges, Some(said), on, self.at);
        review.expect("it has two stamps");
        self.send(&mut log, &mut places);
        self.resolved(&mut log, &why).expect("it was sent");

        let test = Says::Both {
            stamp: Stamp::from(StampKind::Test),
            words: words("Also with a wrong password."),
        };
        add(
            &mut log,
            &mut places,
            "web/app.js",
            &app,
            "await signIn(",
            test,
        );
        let label = Says::Words(words("Call it \"Log in\", as the menu does."));
        add(
            &mut log,
            &mut places,
            "web/login.html",
            &page,
            "<button",
            label,
        );
        let agent = agent();
        for (thread, by, says) in [
            (
                &why,
                &agent,
                "Without it the browser loads the page again, and the error is gone.",
            ),
            (
                &rename,
                &agent,
                "What do you want it to be called? It is a page, and no form.",
            ),
            (&rename, &Caller::Me, "`page`, then."),
        ] {
            let replied = log.reply(NamedThread::Thread(thread.id), by, words(says), self.at);
            replied.expect("it was sent");
        }
        log
    }

    /// A comment on the one line of `text` that has `line` in it.
    fn comment(&self, path: &str, text: &str, line: &str, says: Says) -> NewComment {
        let at = text.lines().position(|it| it.contains(line));
        let at = at.and_then(|at| u32::try_from(at).ok());
        let lines = LineRange {
            start: at.expect("a line of the seed") + 1,
            count: 1,
        };
        let place = Sided::New(Span {
            lines,
            columns: None,
        });
        let texts = FileSides {
            old: None,
            new: Some(text),
        };
        let mut files = self.patch.files().iter();
        let file = files.find(|file| file.path() == path);
        let anchor = Anchor::new(file.expect("a file of the seed"), place, texts);
        let anchor = anchor.expect("a place of the seed");
        let written_in = FileHash::of(&anchor, texts);
        NewComment {
            sits: Sits::of(&anchor, written_in, self.patch, texts),
            anchor,
            written_on: self.range.clone(),
            of_head: ChangeHead::Pushed,
            written_in,
            says,
        }
    }

    /// Everything in `log` went to the session that made the change.
    fn send(&self, log: &mut ReviewLog, places: &mut Places) {
        let request = RequestId::new("seeded-stamps").expect("the ID of a request");
        let send = ToSend {
            request: request.clone(),
            to: "claude@widgets/auth".parse().expect("an address"),
            title: "widgets#12".to_owned(),
            head: self.range.head.clone(),
            diff: DiffAtHead::Read,
            placed_at: PlacedAt::BothHeads,
            most: usize::MAX,
        };
        log.take_to_send(send, places).expect("stamps to send");
        let message = Some("msg-5eed00-1".parse().expect("the ID of a message"));
        let how = SendingEnded::Sent { message };
        log.end_sending(&request, how, places, PlacedAt::BothHeads, self.at)
            .expect("it was on its way");
    }

    fn resolved(&self, log: &mut ReviewLog, thread: &Thread) -> Result<Thread, CommentError> {
        log.resolve(NamedThread::Thread(thread.id), &agent(), self.at)
    }
}

/// The session that made the change.
fn agent() -> Caller {
    Caller::Session {
        id: SessionId::from("c3d4e5f6"),
        address: "claude@widgets/auth".parse().ok(),
    }
}
