//! The state of the questions in one window.

use std::collections::{BTreeMap, BTreeSet};

use chrono::TimeDelta;
use komrade_control_api::StreamMessage;
use komrade_hq_shell::{Names, SessionName, Timestamp};
use komrade_kernel::QuestionId;
use komrade_kernel::{Address, SessionId, WorkspaceAddress};
use komrade_questions_api::{self as api, Terminals};
use komrade_questions_api::{PartGiven, QuestionText};
use komrade_sessions_api::{Place, SessionList, SessionListChange};

use crate::answers::{
    AnswerCommand, AnswerIs, AnswerOutcome, Answers, AnswersEvent, AnswersInput, Holds, MyAnswer,
    MyAnswers,
};
use crate::motion::{COMES_IN, Motion, Moving, Side};
use crate::open::{self, OpenRows, Toward};
use crate::question::{
    AnsweredWhere, Asked, DecidedQuestion, Ended, ItemId, Kind, OpenQuestion, Question, Sent,
    Standing,
};
use crate::said::{self, QuestionsMessage};
use crate::wheel::{Distance, Does, Turn, Wheel};
use crate::words;
use crate::writing::{Saying, Writing};

/// How long the keys that answer rest at a question that came under them by itself, or changed.
pub const ANSWERS_REST_FOR: TimeDelta = TimeDelta::milliseconds(700);

/// How long a question has to stand there before a number answers it, when nothing takes the answer back.
pub const FINAL_STANDS_FOR: TimeDelta = TimeDelta::seconds(1);

/// A message of the live stream of the sessions.
pub type SessionsMessage = StreamMessage<SessionList, SessionListChange>;

/// What reaches the questions.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum QuestionsInput {
    /// The stream of the questions brought a message. Until the next one it is as that says, as far as anybody knows.
    Said(QuestionsMessage),
    /// These are all that are open now, with more around them than the daemon says yet.
    Open(Vec<OpenQuestion>),
    /// The daemon that answers does not serve the questions.
    NotServed,
    /// These are the ones that are decided, the newest first.
    Decided(Vec<DecidedQuestion>),
    /// The stream of the sessions brought a message. They say where the one is that asks.
    Sessions(SessionsMessage),
    /// Nobody says what sessions there are.
    SessionsNotServed,
    /// Where the screen is now.
    Shown(Shown),
    /// Something I did, by a key or a click.
    Command(QuestionsCommand),
    /// Nobody says what is open until the daemon is heard again. It is still as it was, as far as anybody knows.
    Away,
    /// What came of a [`QuestionsEvent::Answer`].
    Came {
        question: QuestionId,
        outcome: AnswerOutcome,
    },
    /// The wheel turned over the question in the Briefing.
    Turned(Turn),
    TimePassed,
}

/// Where the screen is.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Shown {
    /// The list, with the question that I am at next to it.
    List,
    /// That question alone, which fills the window.
    Briefing,
    /// I went from it to another place, and come back from there.
    BehindAnotherPlace,
    /// I am at a workspace.
    #[default]
    Away,
}

/// Which questions are listed.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Filter {
    #[default]
    Open,
    Decided,
}

/// Something I did on the screen.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum QuestionsCommand {
    Next,
    Previous,
    /// Go to this question.
    GoTo(ItemId),
    Show(Filter),
    /// Show the question that I am at in the Briefing, or go back from there.
    ToggleBriefing,
    /// Show what is decided, or what is open again.
    ToggleDecided,
    /// Answer with what I have, or else with what is recommended. When I am at no question, show the first of those that
    /// came, or go back when none did.
    GoOn,
    /// Take the answer with this number.
    Choose(usize),
    Say(Saying),
    /// Ask me again in an hour.
    Later,
    /// Go to this part of the question, from 0.
    GoToPart(usize),
    /// Put the keys in the field.
    EnterField,
    LeaveField,
    /// This is in the field.
    Write(QuestionText),
    /// Answer with what is in the field.
    Submit,
    /// Go one part back in a question that I am in, and otherwise take back what I answered last.
    TakeBackTheLast,
    TakeBack(ItemId),
    /// Send what is held, though nobody knows whether its question waits.
    SendAllTheSame(ItemId),
    /// Go to the session that asks.
    GoToSession,
}

/// What the app has to do, or the rest of it may care about.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum QuestionsEvent {
    /// This many are open now, which is another number than before.
    Waits(usize),
    /// I want to go to the session that asks, in its workspace.
    SessionAsked {
        workspace: WorkspaceAddress,
        session: SessionId,
    },
    /// I want to go to the session that asks, which is in no workspace and so has no tab.
    TerminalAsked(SessionName),
    /// I want to go to the session that asks, which is gone.
    SessionIsGone,
    /// I want to see the question that I am at in the Briefing.
    BriefingAsked,
    /// The question in the Briefing scrolls by so much.
    Scrolled(Distance),
    /// Ask the daemon to take this. What comes of it is taken in as [`QuestionsInput::Came`], always. The same answer may
    /// come again, and has to count once.
    Answer {
        question: QuestionId,
        given: Vec<PartGiven>,
    },
    /// I wanted to take back the last answer, which left already.
    TooLate {
        question: QuestionId,
    },
    FieldEntered,
    FieldLeft,
    /// An answer of mine was not sent: say this.
    NotAnswered {
        question: QuestionId,
        reason: String,
    },
    /// I am done here, and want to go back to where I came from.
    Done,
}

/// The questions, as the window shows them.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct QuestionsView {
    /// How many are open.
    pub waits: usize,
    pub filter: Filter,
    /// The rows of the list, from top to bottom.
    pub rows: Vec<RowView>,
    pub selected: Option<ItemId>,
    /// How many came while I was at none, because none was open.
    pub came: usize,
    /// Whether it is known of every agent if it waits.
    pub terminals: Terminals,
    /// Why nobody can say that nothing is open.
    pub not_known: Option<NotKnown>,
    pub kept: Kept,
    pub names: Names,
    /// How the question in the Briefing moves.
    pub motion: Motion,
    /// What I have for the question that I am at, while I can answer it here.
    pub writing: Option<Writing>,
    pub field: Field,
    /// The question whose answer `⌘Z` takes back.
    pub answered_last: Option<ItemId>,
}

/// Whether the keys are in the field of the question.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Field {
    HasTheKeys,
    #[default]
    HasNot,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NotKnown {
    NotSaidYet,
    /// The daemon does not serve them.
    NotServed,
}

/// Whether anybody keeps what is decided.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Kept {
    #[default]
    NotYet,
    Kept,
}

/// One question on the list, with all that a row of any form says of it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RowView {
    pub question: Question,
    pub is: RowIs,
    /// What I answered in this window.
    pub mine: Option<MyAnswer>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RowIs {
    Open {
        standing: Standing,
        answered: AnsweredWhere,
        /// What I answered, when its agent does not have it yet.
        sent: Option<Sent>,
    },
    /// It ended while I was there.
    Left,
    Decided(Ended),
}

impl From<&OpenQuestion> for RowView {
    fn from(open: &OpenQuestion) -> Self {
        Self {
            question: open.question.clone(),
            is: RowIs::Open {
                standing: open.standing,
                answered: open.answered_where(),
                sent: open.sent.clone(),
            },
            mine: None,
        }
    }
}

impl RowView {
    /// Whether it waits for my answer.
    pub fn is_open(&self) -> bool {
        match &self.is {
            // Nobody took what I answered, and it asks in its terminal again.
            RowIs::Open {
                sent: Some(_),
                answered: AnsweredWhere::InItsTerminal,
                ..
            } => true,
            RowIs::Open { sent, .. } => sent.is_none() && self.mine.is_none(),
            RowIs::Left | RowIs::Decided(_) => false,
        }
    }

    /// Whether I can answer it here.
    pub fn takes_an_answer(&self) -> bool {
        match self.is {
            RowIs::Open { answered, .. } => self.is_open() && answered == AnsweredWhere::Here,
            RowIs::Left | RowIs::Decided(_) => false,
        }
    }
}

/// What was said to be open.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
enum Said {
    #[default]
    NotYet,
    NotServed,
    Open(Vec<OpenQuestion>),
}

/// How the rows of what is open are made.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Listing {
    Anew,
    GoesOn,
}

impl QuestionsView {
    /// Which row I am at, from 0, or nothing in the silence.
    pub fn place_of_the_selected(&self) -> Option<usize> {
        let selected = self.selected.as_ref()?;
        self.rows.iter().position(|it| it.question.id == *selected)
    }
}

/// Where the Briefing begins when it comes to the front.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
enum Begins {
    #[default]
    AtTheFirst,
    /// I asked for the question that I am at.
    WhereIAm,
}

/// The state of the questions in one window.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct QuestionsState {
    said: Said,
    /// What the daemon says, once its stream is open.
    followed: Option<api::OpenQuestions>,
    open: OpenRows,
    /// None while nobody keeps them.
    decided: Option<Vec<RowView>>,
    /// The one that I am at among those that are decided.
    at_decided: Option<ItemId>,
    sessions: Option<SessionList>,
    shown: Shown,
    briefing_begins: Begins,
    moving: Moving,
    wheel: Wheel,
    filter: Filter,
    answers: Answers,
    mine: MyAnswers,
    /// What I have for each question that I did not answer. It is there for as long as the window.
    writing: BTreeMap<QuestionId, Writing>,
    field: Field,
    /// Until when no key answers, because the question came or changed under me.
    rests_until: Option<Timestamp>,
    /// Since when I am at the question that I am at.
    stands_since: Option<Timestamp>,
    /// How many were last said to be open.
    waited: usize,
    view: QuestionsView,
}

impl QuestionsState {
    pub fn view(&self) -> &QuestionsView {
        &self.view
    }

    pub(crate) fn shown(&self) -> Shown {
        self.shown
    }

    /// The question that I am at.
    pub fn selected(&self) -> Option<&RowView> {
        let selected = self.view.selected.as_ref()?;
        self.view.rows.iter().find(|it| it.question.id == *selected)
    }

    /// When it has to be told that time passed, if it has to.
    pub fn wakes_at(&self) -> Option<Timestamp> {
        let moves = self.moving.wakes_at().into_iter();
        moves.chain(self.answers.wakes_at()).min()
    }

    /// Whether another question is coming into the Briefing. A key that I hold brings no further one before.
    pub fn is_coming(&self, now: Timestamp) -> bool {
        self.moving.is_coming(now)
    }

    pub fn handle(&mut self, input: QuestionsInput, now: Timestamp) -> Vec<QuestionsEvent> {
        let mut events = Vec::new();
        self.moving.time_passed(now);
        let was_in_the_briefing = self.shown == Shown::Briefing;
        let (was_at, was_place) = (self.open.selected().cloned(), self.open.place());
        let (was_shown, was_field) = (self.shown, self.field);
        // Only what the daemon says changes a question under me.
        let was_asked = match input {
            QuestionsInput::Open(_) | QuestionsInput::Said(_) => Some(self.asks_me()),
            _ => None,
        };
        // Nothing is over because nobody says any more what is open.
        let mut list = match (self.shown, &self.said) {
            (Shown::Away, _) | (_, Said::NotYet | Said::NotServed) => Listing::Anew,
            (Shown::List | Shown::Briefing | Shown::BehindAnotherPlace, Said::Open(_)) => {
                Listing::GoesOn
            }
        };
        match input {
            QuestionsInput::Said(message) => {
                self.follow(message);
                events.extend(self.hears_what_waits(now));
            }
            QuestionsInput::Open(open) => {
                self.said = Said::Open(open);
                events.extend(self.hears_what_waits(now));
            }
            QuestionsInput::NotServed => {
                self.said = Said::NotServed;
                list = Listing::Anew;
                events.extend(self.tells(AnswersInput::Away, now));
            }
            QuestionsInput::Decided(decided) => {
                let rows: Vec<_> = decided.into_iter().map(RowView::from).collect();
                let at = self.at_decided.as_ref();
                let is_there = rows.iter().any(|it| at == Some(&it.question.id));
                if !is_there {
                    self.at_decided = rows.first().map(|it| it.question.id.clone());
                }
                self.decided = Some(rows);
            }
            QuestionsInput::Sessions(message) => self.take_sessions(message),
            QuestionsInput::SessionsNotServed => self.sessions = None,
            QuestionsInput::Shown(shown) => {
                if shown == Shown::Away {
                    list = Listing::Anew;
                    self.open.leaves();
                    self.filter = Filter::Open;
                    let decided = self.decided.iter().flatten().next();
                    self.at_decided = decided.map(|it| it.question.id.clone());
                }
                self.comes_to(shown);
            }
            QuestionsInput::Command(command) => match self.command(command, now) {
                Some(Wants::Event(event)) => events.push(event),
                Some(Wants::Answer(command)) => {
                    events.extend(self.tells(AnswersInput::Command(command), now));
                }
                None => {}
            },
            QuestionsInput::Away => events.extend(self.tells(AnswersInput::Away, now)),
            QuestionsInput::Came { question, outcome } => {
                let came = AnswersInput::Came { question, outcome };
                events.extend(self.tells(came, now));
            }
            QuestionsInput::Turned(turn) => events.extend(self.turned(turn, now)),
            QuestionsInput::TimePassed => {
                events.extend(self.tells(AnswersInput::TimePassed, now));
            }
        }
        self.renew(list);
        if self.shown != Shown::Briefing {
            self.moving.stop();
        } else if was_in_the_briefing && self.open.selected() != was_at.as_ref() {
            let from = match self.open.place() > was_place {
                true => Side::Below,
                false => Side::Above,
            };
            self.moving.come(was_at.clone(), from, now);
        }
        self.view.motion = self.moving.motion().clone();
        self.settles_the_keys(was_asked, was_at.as_ref(), was_shown, now);
        events.extend(match (was_field, self.field) {
            (Field::HasNot, Field::HasTheKeys) => Some(QuestionsEvent::FieldEntered),
            // Whoever brought another screen put the keys there.
            (Field::HasTheKeys, Field::HasNot) if self.shown == was_shown => {
                Some(QuestionsEvent::FieldLeft)
            }
            (Field::HasTheKeys | Field::HasNot, _) => None,
        });
        events.extend(self.says_how_many_wait());
        events
    }

    /// The question that I am at, as far as it asks me something.
    fn asks_me(&self) -> Option<(ItemId, Asked)> {
        let row = self.selected().filter(|it| it.is_open())?;
        Some((row.question.id.clone(), row.question.asked.clone()))
    }

    /// Says from when a key answers, and where the keys are, after something happened.
    fn settles_the_keys(
        &mut self,
        was_asked: Option<Option<(ItemId, Asked)>>,
        was_at: Option<&ItemId>,
        was_shown: Shown,
        now: Timestamp,
    ) {
        let is_another = self.open.selected() != was_at || self.shown != was_shown;
        if was_asked.is_some_and(|before| before != self.asks_me()) {
            self.rests_until = Some(now + ANSWERS_REST_FOR);
        } else if is_another {
            // The key that brought it here may be pressed twice: it answered the one before, or opened the screen.
            self.rests_until = self.rests_until.max(Some(now + COMES_IN));
        }
        if is_another {
            self.stands_since = Some(now);
        }
        let writing = self.selected().filter(|it| it.takes_an_answer());
        let writing = writing.and_then(|it| self.writing_to(&it.question));
        if is_another || writing.is_none() {
            self.field = Field::HasNot;
        }
        self.view.field = self.field;
        self.view.writing = writing;
    }

    fn writing_to(&self, question: &Question) -> Option<Writing> {
        let ItemId::Question(id) = &question.id else {
            return None;
        };
        let began = self.writing.get(id);
        // Its parts can be others than they were.
        let began = began.filter(|it| it.parts.len() == question.parts().len());
        Some(began.cloned().unwrap_or_else(|| Writing::to(question)))
    }

    /// The question `id`, also when it ended while I was away.
    fn question(&self, id: &QuestionId) -> Option<Question> {
        let mut rows = self.open.rows().iter();
        let is_it = |it: &ItemId| matches!(it, ItemId::Question(it) if it == id);
        let row = rows.find(|it| is_it(&it.question.id));
        row.map(|it| it.question.clone()).or_else(|| {
            let over = self.followed.as_ref()?.over(id)?;
            Some(Question::from(&over.question))
        })
    }

    fn follow(&mut self, message: QuestionsMessage) {
        match message {
            StreamMessage::Snapshot(snapshot) | StreamMessage::Resync(snapshot) => {
                self.followed = Some(snapshot.state);
            }
            StreamMessage::Change(change) => {
                if let Some(followed) = &mut self.followed {
                    followed.apply(change.change);
                }
            }
        }
        if let Some(followed) = &self.followed {
            self.said = Said::Open(said::open(followed));
        }
    }

    /// Which of them wait is taken in before the rest, so no answer leaves for one that is over.
    fn hears_what_waits(&mut self, now: Timestamp) -> Vec<QuestionsEvent> {
        let Said::Open(open) = &self.said else {
            return Vec::new();
        };
        let (mut waits, mut answered) = (BTreeSet::new(), BTreeSet::new());
        for it in open {
            if let ItemId::Question(id) = &it.question.id {
                let into = match it.sent {
                    Some(_) => &mut answered,
                    None => &mut waits,
                };
                into.insert(id.clone());
            }
        }
        let answered = answered.into_iter().map(|question| AnswersInput::Came {
            question,
            outcome: AnswerOutcome::Sent,
        });
        let waits = [AnswersInput::Waits(waits)].into_iter();
        let inputs = waits.chain(answered).chain([AnswersInput::Heard]);
        inputs.flat_map(|it| self.tells(it, now)).collect()
    }

    /// Has the answers take in `input`, and takes in what they say of it.
    fn tells(&mut self, input: AnswersInput, now: Timestamp) -> Vec<QuestionsEvent> {
        let said = self.answers.handle(input, now).into_iter();
        said.filter_map(|it| self.hears(it)).collect()
    }

    fn hears(&mut self, said: AnswersEvent) -> Option<QuestionsEvent> {
        match said {
            AnswersEvent::Changed(mine) => {
                let is_sent = |id: &QuestionId| {
                    let answer = mine.to(id);
                    answer.is_some_and(|it| it.is == AnswerIs::Sent)
                };
                self.writing.retain(|id, _| !is_sent(id));
                self.mine = mine;
                None
            }
            AnswersEvent::Answer { question, given } => {
                Some(QuestionsEvent::Answer { question, given })
            }
            AnswersEvent::NotSent { question, reason } => {
                self.can_be_written_again(&question);
                Some(QuestionsEvent::NotAnswered { question, reason })
            }
            AnswersEvent::Dropped { question, given } => {
                self.writing.remove(&question);
                let known = self.question(&question);
                let reason = words::dropped(known.as_ref(), &given);
                Some(QuestionsEvent::NotAnswered { question, reason })
            }
            AnswersEvent::TookBack { question } => {
                self.can_be_written_again(&question);
                self.filter = Filter::Open;
                // One that was for later has no row until now.
                self.renew(Listing::GoesOn);
                self.open.select(&ItemId::Question(question));
                None
            }
            AnswersEvent::TooLate { question } => Some(QuestionsEvent::TooLate { question }),
        }
    }

    fn can_be_written_again(&mut self, question: &QuestionId) {
        if let Some(writing) = self.writing.get_mut(question) {
            writing.is_back();
        }
    }

    /// The question that a key answers at `now`, if one does.
    fn takes_an_answer(&self, now: Timestamp) -> Option<&Question> {
        // A clock that was set back holds no key for longer than it should.
        let rests = |until: Timestamp, so_long| now < until && until <= now + so_long;
        let is_in_front = matches!(self.shown, Shown::List | Shown::Briefing);
        let rests = self.moving.is_coming(now)
            || self
                .rests_until
                .is_some_and(|until| rests(until, ANSWERS_REST_FOR));
        let row = self.selected().filter(|it| it.takes_an_answer())?;
        (is_in_front && !rests).then_some(&row.question)
    }

    /// Whether I am at the question for long enough to take an answer that nothing takes back.
    fn has_stood(&self, question: &Question, now: Timestamp) -> bool {
        let since = self.stands_since.unwrap_or(now);
        question.kind() != Kind::Final || now >= since + FINAL_STANDS_FOR
    }

    /// Changes what I have for the question that I am at, and answers it once `with` says with what.
    fn answers(
        &mut self,
        now: Timestamp,
        with: impl FnOnce(&mut Writing, &Question) -> Option<Vec<PartGiven>>,
    ) -> Option<Wants> {
        let question = self.takes_an_answer(now)?.clone();
        let ItemId::Question(id) = question.id.clone() else {
            return None;
        };
        let mut writing = self.writing_to(&question)?;
        let given = with(&mut writing, &question);
        self.writing.insert(id.clone(), writing);
        let given = given?;
        self.open.go_to_the_next_open();
        Some(Wants::Answer(AnswerCommand::Give {
            question: id,
            given,
        }))
    }

    fn comes_to(&mut self, shown: Shown) {
        let leaves_the_briefing = self.shown == Shown::Briefing && shown == Shown::List;
        if leaves_the_briefing && !self.selected().is_some_and(RowView::is_open) {
            self.open.go_to_the_next_open();
        }
        let begins = std::mem::take(&mut self.briefing_begins);
        // I come back to the question that I left there.
        let comes = shown == Shown::Briefing && matches!(self.shown, Shown::List | Shown::Away);
        if comes {
            self.filter = Filter::Open;
            self.wheel = Wheel::default();
            if begins == Begins::AtTheFirst {
                self.open.go_to_the_first();
            }
        }
        self.shown = shown;
    }

    fn turned(&mut self, turn: Turn, now: Timestamp) -> Option<QuestionsEvent> {
        if self.shown != Shown::Briefing {
            return None;
        }
        match self.wheel.turn(turn, now) {
            Does::Nothing => {}
            Does::Scrolls(by) => return Some(QuestionsEvent::Scrolled(by)),
            Does::Follows(by) => self.moving.follow(by, now),
            Does::Next => self.go(Toward::Next, now),
            Does::Previous => self.go(Toward::Previous, now),
        }
        None
    }

    fn command(&mut self, command: QuestionsCommand, now: Timestamp) -> Option<Wants> {
        match command {
            QuestionsCommand::Next => self.go(Toward::Next, now),
            QuestionsCommand::Previous => self.go(Toward::Previous, now),
            QuestionsCommand::ToggleBriefing => match (self.shown, self.filter) {
                (Shown::Briefing, _) => return Some(Wants::Event(QuestionsEvent::Done)),
                (Shown::List, Filter::Open) if self.open.selected().is_some() => {
                    self.briefing_begins = Begins::WhereIAm;
                    return Some(Wants::Event(QuestionsEvent::BriefingAsked));
                }
                (Shown::List | Shown::BehindAnotherPlace | Shown::Away, _) => {}
            },
            QuestionsCommand::GoTo(id) => match self.filter {
                Filter::Open => self.open.select(&id),
                Filter::Decided => {
                    let mut decided = self.decided.iter().flatten();
                    if decided.any(|it| it.question.id == id) {
                        self.at_decided = Some(id);
                    }
                }
            },
            QuestionsCommand::Show(filter) => self.filter = filter,
            QuestionsCommand::ToggleDecided => {
                self.filter = match self.filter {
                    Filter::Open => Filter::Decided,
                    Filter::Decided => Filter::Open,
                }
            }
            QuestionsCommand::GoOn => {
                let is_at_none = self.filter == Filter::Open && self.open.selected().is_none();
                if is_at_none && self.view.not_known.is_none() {
                    if self.view.came == 0 {
                        return Some(Wants::Event(QuestionsEvent::Done));
                    }
                    self.open.go_to_the_first();
                    return None;
                }
                return self.answers(now, |it, question| it.go_on(question));
            }
            QuestionsCommand::Choose(number) => {
                let question = self.takes_an_answer(now)?;
                if self.has_stood(question, now) {
                    return self.answers(now, |it, question| it.choose(question, number));
                }
            }
            QuestionsCommand::Say(saying) => {
                return self.answers(now, |it, question| it.say(question, saying));
            }
            QuestionsCommand::Submit => {
                return self.answers(now, |it, question| it.submit(question));
            }
            QuestionsCommand::GoToPart(part) => {
                return self.answers(now, |it, _| {
                    it.go_to(part);
                    None
                });
            }
            QuestionsCommand::Later => {
                let ItemId::Question(question) = self.takes_an_answer(now)?.id.clone() else {
                    return None;
                };
                self.open.go_to_the_next_open();
                let later = AnswerCommand::Later { question };
                return Some(Wants::Answer(later));
            }
            // A click has put the keys there already, so this waits for no rest: only sending does.
            QuestionsCommand::EnterField => {
                self.selected().filter(|it| it.takes_an_answer())?;
                self.field = Field::HasTheKeys;
            }
            QuestionsCommand::LeaveField => self.field = Field::HasNot,
            // What I type is mine, also while no key answers.
            QuestionsCommand::Write(words) => {
                let row = self.selected().filter(|it| it.takes_an_answer())?;
                let mut writing = self.writing_to(&row.question)?;
                if let ItemId::Question(id) = row.question.id.clone() {
                    writing.write(words);
                    self.writing.insert(id, writing);
                }
            }
            QuestionsCommand::TakeBackTheLast => {
                let row = self.selected().filter(|it| it.takes_an_answer());
                let began = row
                    .and_then(|it| Some((it.question.id.clone(), self.writing_to(&it.question)?)));
                if let Some((ItemId::Question(id), mut writing)) = began
                    && self.shown != Shown::Away
                    && writing.go_back()
                {
                    self.writing.insert(id, writing);
                    return None;
                }
                return Some(Wants::Answer(AnswerCommand::TakeBackTheLast));
            }
            QuestionsCommand::TakeBack(ItemId::Question(question)) => {
                return Some(Wants::Answer(AnswerCommand::TakeBack { question }));
            }
            QuestionsCommand::SendAllTheSame(ItemId::Question(question)) => {
                let send = AnswerCommand::SendAllTheSame { question };
                return Some(Wants::Answer(send));
            }
            QuestionsCommand::TakeBack(ItemId::Terminal { .. })
            | QuestionsCommand::SendAllTheSame(ItemId::Terminal { .. }) => {}
            QuestionsCommand::GoToSession => return self.goes_to_the_session().map(Wants::Event),
        }
        None
    }

    fn go(&mut self, toward: Toward, now: Timestamp) {
        if self.shown == Shown::Briefing {
            if !self.open.step(toward) {
                let toward = match toward {
                    Toward::Next => Side::Below,
                    Toward::Previous => Side::Above,
                };
                self.moving.give(toward, now);
            }
            return;
        }
        match self.filter {
            Filter::Open => self.open.go(toward),
            Filter::Decided => {
                let decided = self.decided.as_deref().unwrap_or_default();
                open::go(decided, &mut self.at_decided, toward);
            }
        }
    }

    fn goes_to_the_session(&self) -> Option<QuestionsEvent> {
        let id = &self.selected()?.question.asker.session;
        let mut sessions = self.sessions.iter().flat_map(|it| &it.sessions);
        let Some(session) = sessions.find(|it| it.id == *id) else {
            return Some(QuestionsEvent::SessionIsGone);
        };
        let id = session.id.clone();
        Some(match &session.place {
            Place::Workspace { workspace } => QuestionsEvent::SessionAsked {
                workspace: workspace.clone(),
                session: id,
            },
            Place::Home { .. } | Place::Free => QuestionsEvent::TerminalAsked(SessionName {
                id,
                name: session.name.clone(),
            }),
        })
    }

    fn take_sessions(&mut self, message: SessionsMessage) {
        match message {
            StreamMessage::Snapshot(snapshot) | StreamMessage::Resync(snapshot) => {
                self.sessions = Some(snapshot.state);
            }
            StreamMessage::Change(change) => {
                if let Some(sessions) = &mut self.sessions {
                    sessions.apply(change.change);
                }
            }
        }
    }

    fn renew(&mut self, list: Listing) {
        let (now, not_known): (&[_], _) = match &self.said {
            Said::Open(open) => (open, None),
            Said::NotYet => (&[], Some(NotKnown::NotSaidYet)),
            Said::NotServed => (&[], Some(NotKnown::NotServed)),
        };
        match list {
            Listing::Anew => self.open.anew(now, &self.mine),
            Listing::GoesOn => self.open.go_on(now, &self.mine),
        }
        let waits = now.iter().filter(|it| self.waits(it)).count();
        let (rows, selected) = match self.filter {
            Filter::Open => (self.open.rows().to_vec(), self.open.selected()),
            Filter::Decided => (
                self.decided.clone().unwrap_or_default(),
                self.at_decided.as_ref(),
            ),
        };
        let is_at_none = self.filter == Filter::Open && selected.is_none();
        let addresses: Vec<_> = rows.iter().filter_map(address_of).collect();
        self.view = QuestionsView {
            waits,
            filter: self.filter,
            selected: selected.cloned(),
            came: match is_at_none {
                true => rows.iter().filter(|it| it.is_open()).count(),
                false => 0,
            },
            terminals: match &self.followed {
                Some(followed) => followed.terminals,
                None => Terminals::Known,
            },
            not_known,
            kept: match self.decided {
                Some(_) => Kept::Kept,
                None => Kept::NotYet,
            },
            names: Names::new(&addresses, None),
            motion: Motion::Still,
            writing: None,
            field: Field::HasNot,
            answered_last: self.mine.last().cloned().map(ItemId::Question),
            rows,
        };
    }

    /// Whether it needs me: also when I answered it, and only I can say whether that leaves.
    fn waits(&self, open: &OpenQuestion) -> bool {
        let mine = match &open.question.id {
            ItemId::Question(id) => self.mine.to(id),
            ItemId::Terminal { .. } => None,
        };
        let is_stuck = mine.is_none_or(|it| it.is == AnswerIs::Held(Holds::NotKnown));
        open.is_back() || (open.sent.is_none() && is_stuck)
    }

    fn says_how_many_wait(&mut self) -> Option<QuestionsEvent> {
        let waits = self.view.waits;
        let before = std::mem::replace(&mut self.waited, waits);
        (before != waits).then_some(QuestionsEvent::Waits(waits))
    }
}

impl From<DecidedQuestion> for RowView {
    fn from(decided: DecidedQuestion) -> Self {
        Self {
            question: decided.question,
            is: RowIs::Decided(decided.ended),
            mine: None,
        }
    }
}

/// What comes of something I did.
enum Wants {
    Event(QuestionsEvent),
    Answer(AnswerCommand),
}

/// The address of whoever asks, as the names know it.
pub(crate) fn address_of(row: &RowView) -> Option<Address> {
    let address = row.question.asker.address.as_ref()?;
    Some(Address::Session {
        session: address.session.clone(),
        workspace: address.workspace.clone(),
    })
}
