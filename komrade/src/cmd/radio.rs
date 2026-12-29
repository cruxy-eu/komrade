//! `komrade radio`: mail between the sessions and me.
//!
//! What I read is in the theme of the Walkie Talkie, and what an agent reads is plain. The facts come first in both.

mod listen;

use std::cell::Cell;
use std::collections::BTreeSet;
use std::io::{IsTerminal, Read as _};
use std::path::PathBuf;
use std::time::Duration;

use backon::{ConstantBuilder, Retryable};
use clap::{Args, ValueEnum};
use humantime_serde::re::humantime;
use komrade_agents::{
    AdviceToRead, AsksToRead, ChoiceToRead, LineWidth, MailToRead, MailWriter, UndoingToRead,
    mail_text, quoted_cell, what_mail_counts_for,
};
use komrade_control_client::SendError as Unsent;
use komrade_machine::prelude::*;
use komrade_questions_client as questions;
use komrade_walkie_talkie_client::{
    Address, Advice, Ask, Check, CheckError, Checked, Choice, Field, Lacking, ListSafehouses,
    ListedSafehouse, ListedSafehouses, MailReference, MailText, Message, MessageId,
    MessageReference, MessagesOf, Only, Opener, Reaches, Read, Reply, SafehouseId, Send, SendError,
    SendKind, Sent, TakeBack, Then, Timestamp, Undoing, WaitForMail, Waited, WaitsForMain, WentOn,
    WorkspaceAddress, WorkspaceNotKnown, Writer,
};
use serde::Serialize;
use tokio::time::Instant;

use crate::cmd::workspace::named::{Named, named};
use crate::error::CmdError;
use crate::fmt::table::Table;
use crate::global::here;
use crate::live::TextOrJson;
use crate::local_daemon::asking::{Asks, as_who_asks, not_reached_by_an_agent};
use crate::local_daemon::{ControlPlane, SocketArgs};

/// How much text one `check` prints. Claude Code keeps about 30,000 characters of what a command prints.
const CHARACTERS: usize = 24_000;

/// How many safehouses `list` prints.
const MOST_LISTED: usize = 50;

/// How often a request is sent while no answer comes. The daemon carries it out once.
const TRIES: usize = 3;

/// How long a daemon that broke off has to come back before the next try.
const BETWEEN_TRIES: Duration = Duration::from_secs(1);

use crate::cmd::typed_question::{self as question, AsksArgs};
pub use listen::{RadioListenArgs, radio_listen};

/// What everything of `komrade radio` takes.
#[derive(Args)]
pub struct RadioArgs {
    /// Output format
    #[arg(short, long, value_enum, default_value = "text")]
    pub output: TextOrJson,

    #[command(flatten)]
    pub daemon: SocketArgs,
}

/// Arguments for `komrade radio send`.
#[derive(Args)]
pub struct RadioSendArgs {
    /// Who gets it: a session, as `claude@kp/0.19/api`, or `claude@api` for one near you, or the name of the user
    #[arg(long)]
    pub to: String,

    /// What it is about, in one line
    #[arg(long)]
    pub subject: String,

    /// What else there is to say
    #[arg(long, conflicts_with = "body_file")]
    pub body: Option<String>,

    /// The file that holds the body, or `-` for the standard input
    #[arg(long)]
    pub body_file: Option<PathBuf>,

    /// What it wants of its reader
    #[arg(long = "type", value_enum, default_value = "note")]
    pub kind: SentKind,

    /// An answer that a question gives to choose from, and what it leads to, as `main: 0.19 ships with the bug`. Once for
    /// each, 2 to 8
    #[arg(long = "option", value_name = "ANSWER: LEADS TO", allow_hyphen_values = true, value_parser = question::text)]
    pub options: Vec<String>,

    /// The safehouse that it goes on in, as `sh-7f3a9c-813`. A new one when it is left out
    #[arg(long = "in")]
    pub within: Option<SafehouseId>,

    /// The ID that an earlier try printed, so that the message is not sent twice
    #[arg(long)]
    pub request: Option<String>,

    #[command(flatten)]
    pub radio: RadioArgs,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
pub enum SentKind {
    /// It is there to be read
    Note,
    /// It waits for an answer
    Question,
    /// Work stands still until somebody acts
    Escalation,
}

/// How long a command waits for what is not there yet.
#[derive(Args, Default)]
pub struct WaitArgs {
    /// Wait until it is there. The exit code is 3 when the time was over first
    #[arg(long)]
    pub wait: bool,

    /// How long to wait at most, as `90s` or `5m`. For as long as it takes when it is left out
    #[arg(long, requires = "wait", value_parser = humantime::parse_duration)]
    pub timeout: Option<Duration>,
}

/// How a command that may wait ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Heard {
    /// It did not wait, or what it waited for is there.
    Done,
    NothingInTime,
}

/// The moment at which a wait is over.
#[derive(Debug, Clone, Copy)]
enum Until {
    ItIsThere,
    Moment(Instant),
}

impl Until {
    /// A time that no clock holds is as good as none.
    fn after(timeout: Option<Duration>) -> Self {
        let moment = timeout.and_then(|timeout| Instant::now().checked_add(timeout));
        moment.map_or(Self::ItIsThere, Self::Moment)
    }

    fn is_over(self) -> bool {
        match self {
            Self::ItIsThere => false,
            Self::Moment(moment) => Instant::now() >= moment,
        }
    }

    /// Lets some time go by before the next try, and no more than there is.
    async fn pause(self) {
        let next = Instant::now() + BETWEEN_TRIES;
        tokio::time::sleep_until(match self {
            Self::ItIsThere => next,
            Self::Moment(moment) => next.min(moment),
        })
        .await;
    }
}

/// Arguments for `komrade radio ask`.
#[derive(Args)]
pub struct RadioAskArgs {
    /// Who is asked: a session, as `claude@kp/0.19/api`, or `claude@api` for one near you, or the name of the user
    #[arg(long, required_unless_present = "instead_of")]
    pub to: Option<String>,

    /// The open question of yours that this one takes the place of, as `msg-7f3a9c-815` or `815`. That one is closed, and
    /// `--to` may be left out
    #[arg(long, conflicts_with = "within")]
    pub instead_of: Option<MessageReference>,

    /// The question, in one line. Without a body it may have more, and a list shows the first one
    #[arg(required = true)]
    pub question: Vec<String>,

    /// What else there is to say
    #[arg(long, conflicts_with = "body_file")]
    pub body: Option<String>,

    /// The file that holds the body, or `-` for the standard input
    #[arg(long)]
    pub body_file: Option<PathBuf>,

    /// The safehouse that it goes on in, as `sh-7f3a9c-813`. A new one when it is left out
    #[arg(long = "in")]
    pub within: Option<SafehouseId>,

    #[command(flatten)]
    pub asks: AsksArgs,

    /// Why you cannot say what each answer leads to
    #[arg(long, value_name = "WHY", allow_hyphen_values = true, value_parser = question::text)]
    pub as_it_is: Option<String>,

    /// The ID that an earlier try printed, so that the question is not sent twice
    #[arg(long)]
    pub request: Option<String>,

    #[command(flatten)]
    pub waits: WaitArgs,

    #[command(flatten)]
    pub radio: RadioArgs,
}

/// Arguments for `komrade radio take-back`.
#[derive(Args)]
pub struct RadioTakeBackArgs {
    /// The question that you asked, as `msg-7f3a9c-815` or `815`
    pub question: MessageReference,

    /// Why nobody has to answer it any more
    #[arg(long, value_name = "WHY", allow_hyphen_values = true, value_parser = question::text)]
    pub because: Option<String>,

    /// The ID that an earlier try printed, so that it is not said twice
    #[arg(long)]
    pub request: Option<String>,

    #[command(flatten)]
    pub radio: RadioArgs,
}

/// Arguments for `komrade radio went-on`.
#[derive(Args)]
pub struct RadioWentOnArgs {
    /// The question that you asked, as `msg-7f3a9c-815` or `815`
    pub question: MessageReference,

    /// What you went on with, as `release/0.19`
    #[arg(long, value_name = "WHAT", allow_hyphen_values = true, value_parser = question::text)]
    pub with: String,

    /// The number of the answer that it is, when it is one that your question gives
    #[arg(long, value_name = "NUMBER")]
    pub took: Option<usize>,

    /// The ID that an earlier try printed, so that it is not said twice
    #[arg(long)]
    pub request: Option<String>,

    #[command(flatten)]
    pub radio: RadioArgs,
}

/// Arguments for `komrade radio reply`.
#[derive(Args)]
pub struct RadioReplyArgs {
    /// The message, as `msg-7f3a9c-815` or `815`
    pub message: MessageReference,

    /// What you say to it
    #[arg(
        long,
        conflicts_with = "body_file",
        required_unless_present = "body_file"
    )]
    pub body: Option<String>,

    /// The file that holds what you say, or `-` for the standard input
    #[arg(long)]
    pub body_file: Option<PathBuf>,

    /// The ID that an earlier try printed, so that the reply is not sent twice
    #[arg(long)]
    pub request: Option<String>,

    #[command(flatten)]
    pub radio: RadioArgs,
}

/// Arguments for `komrade radio check`.
#[derive(Args)]
pub struct RadioCheckArgs {
    /// Leave the messages unread
    #[arg(long)]
    pub peek: bool,

    /// The ID that an earlier try printed, which has the same messages again
    #[arg(long)]
    pub request: Option<String>,

    #[command(flatten)]
    pub waits: WaitArgs,

    #[command(flatten)]
    pub radio: RadioArgs,
}

/// Arguments for `komrade radio list`.
#[derive(Args)]
pub struct RadioListArgs {
    /// Those of this address instead of your own, which the user alone may see
    #[arg(long)]
    pub address: Option<String>,

    /// Those with something unread
    #[arg(long)]
    pub unread: bool,

    /// Those in which somebody waits for an answer or an action
    #[arg(long)]
    pub waits_for_me: bool,

    #[command(flatten)]
    pub radio: RadioArgs,
}

/// Arguments for `komrade radio show`.
#[derive(Args)]
pub struct RadioShowArgs {
    /// The safehouse, as `sh-7f3a9c-813`, or a message in it, as `msg-7f3a9c-815` or `815`
    pub safehouse: MailReference,

    #[command(flatten)]
    pub radio: RadioArgs,
}

/// Who reads what a command prints.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Reader {
    Me,
    Agent,
}

/// The daemon, and who asks it.
struct Radio {
    daemon: ControlPlane,
    reader: Reader,
}

impl Radio {
    async fn tuned(args: SocketArgs, asks: Asks) -> Result<Self, CmdError> {
        let reader = match asks {
            Asks::Me => Reader::Me,
            Asks::WithToken(_) | Asks::AsSession(_) => Reader::Agent,
        };
        let daemon = as_who_asks(args, asks).await?;
        Ok(Self { daemon, reader })
    }

    /// The workspace of the directory I am in, which my short addresses start from. The daemon knows that of a session.
    async fn near(&self) -> Option<WorkspaceAddress> {
        if self.reader == Reader::Agent {
            return None;
        }
        // In no workspace, a short address is the one that a single workspace has.
        let (here, tree) = (here().ok()?, self.daemon.tree().await.ok()?);
        match named(&tree, ".", &here).ok()? {
            Named::Exactly(workspace) | Named::Loosely(workspace) => Some(workspace),
        }
    }

    /// Why the daemon gave no answer of its own to a request that changes nothing.
    fn unread(&self, error: &Unsent) -> CmdError {
        match (error, self.reader) {
            (Unsent::Unreachable, Reader::Agent) => not_reached_by_an_agent(&self.daemon),
            _ => self.daemon.unread_answer(error),
        }
    }

    /// Why no answer came to a request that changes something, in whole sentences. What became of it is not said.
    fn why(&self, error: &Unsent) -> String {
        match error {
            Unsent::Unanswered { .. } => "The daemon gave no answer.".to_owned(),
            Unsent::Unavailable { .. } => {
                "The daemon runs, but its mail does not. Its log says why.".to_owned()
            }
            Unsent::Unreadable => "The daemon gave an answer that this komrade cannot read. \
                                   They may be of different versions."
                .to_owned(),
            Unsent::Unreachable | Unsent::NotServed { .. } => self.unread(error).to_string(),
            Unsent::NotRead { .. } | Unsent::NotProven { .. } => {
                format!("The daemon refused to be asked: {error}.")
            }
        }
    }

    async fn send(&self, send: &Send, tried: Tried) -> Result<Sent, CmdError> {
        let client = self.daemon.walkie_talkie();
        self.sent(&send.request, tried, || client.send(send)).await
    }

    async fn ask(&self, ask: &Ask, tried: Tried) -> Result<Sent, CmdError> {
        let client = self.daemon.walkie_talkie();
        self.sent(&ask.request, tried, || client.ask(ask)).await
    }

    async fn take_back(&self, take: &TakeBack, tried: Tried) -> Result<Sent, CmdError> {
        let client = self.daemon.walkie_talkie();
        self.sent(&take.request, tried, || client.take_back(take))
            .await
    }

    async fn went_on(&self, went_on: &WentOn, tried: Tried) -> Result<Sent, CmdError> {
        let client = self.daemon.walkie_talkie();
        self.sent(&went_on.request, tried, || client.went_on(went_on))
            .await
    }

    async fn reply(&self, reply: &Reply, tried: Tried) -> Result<Sent, CmdError> {
        let client = self.daemon.walkie_talkie();
        self.sent(&reply.request, tried, || client.reply(reply))
            .await
    }

    /// Sends what `ask` sends with `request`, or says what is known of it.
    async fn sent<F>(
        &self,
        request: &str,
        tried: Tried,
        ask: impl Fn() -> F,
    ) -> Result<Sent, CmdError>
    where
        F: Future<Output = std::result::Result<std::result::Result<Sent, SendError>, Unsent>>,
    {
        let sent = until_answered(BETWEEN_TRIES, Patience::Tries, ask).await;
        let sent = sent.map_err(|untold| match untold {
            // What came of the try before is not known.
            Untold::NotAsked(error) if tried == Tried::Before => {
                may_be_sent(&self.why(&error), request)
            }
            Untold::NotAsked(Unsent::Unreachable) => match self.reader {
                Reader::Me => CmdError::failed("Nothing was sent: the daemon does not run."),
                Reader::Agent => CmdError::failed(format!(
                    "Nothing was sent. {}",
                    not_reached_by_an_agent(&self.daemon)
                )),
            },
            Untold::NotAsked(error) => self.daemon.unsent(&error),
            Untold::MayBeDone(error) => may_be_sent(&self.why(&error), request),
        })?;
        sent.map_err(|refused| {
            match refused {
                SendError::EarlierNotRead { request, reason } => may_be_sent(
                    &format!("The daemon could not read what was sent before: {reason}."),
                    &request,
                ),
                SendError::NotKept { request, reason } => may_be_sent(
                    &format!("The daemon could not keep the message: {reason}."),
                    &request,
                ),
                SendError::EarlierDamaged { request, reason } => CmdError::failed(format!(
                    "A message was sent with the request {request} before, and the daemon cannot read it any more: \
                     {reason}. Nothing more was sent."
                )),
                refused @ SendError::NotValid {
                    field: Field::Options,
                    ..
                } => CmdError::failed(format!(
                    "Nothing was sent: {refused}. In `--option` the answer ends at the first `: `, and what it leads to \
                     follows. One that is part of the answer is written `\\: `."
                )),
                SendError::GoesBack { lacks } => {
                    let cannot_say = match lacks.iter().any(|it| matches!(it, Lacking::WhatAnswersLeadTo { .. })) {
                        true => " When you cannot say what they lead to, say why with `--as-it-is '<why>'`.",
                        false => "",
                    };
                    CmdError::failed(format!("Nothing was sent: {}.{cannot_say}", question::goes_back(&lacks.iter().map(lacking).collect::<Vec<_>>())))
                }
                ref refused @ SendError::Answered { ref answer, .. } => {
                    CmdError::failed(format!(
                        "Nothing was sent: {refused}. `komrade radio check` has the answer, or `komrade radio show \
                         {answer}` when you read it before."
                    ))
                }
                ref refused @ SendError::StaysFinal { .. } => CmdError::failed(format!(
                    "Nothing was sent: {refused}. Ask again with `--final`."
                )),
                refused => CmdError::failed(format!("Nothing was sent: {refused}.")),
            }
            .into()
        })
    }

    /// Checks until `check` is handed something or the time is over. It checks once more at the end, so the last answer says
    /// how things stand. What there is to know while it waits goes to `say`.
    ///
    /// The daemon may restart meanwhile. Nothing is taken while it waits, so a command that is stopped then loses nothing.
    async fn check_until(
        &self,
        check: &Check,
        first: Patience,
        until: Until,
        say: &dyn Fn(&str),
    ) -> Result<Checked, CmdError> {
        let wait = WaitForMail {
            answer_to: check.answer_to.clone(),
        };
        let mut patience = first;
        let mut said = None;
        let mut say_once = |what: String| {
            if !what.is_empty() && said.as_ref() != Some(&what) {
                say(&what);
                said = Some(what);
            }
        };
        loop {
            match self.try_check(check, patience).await? {
                Ok(checked) if has_something(&checked) || until.is_over() => return Ok(checked),
                Ok(checked) => {
                    say_once(before_waiting(&checked, check));
                    self.wait(&wait, until, &mut say_once).await?;
                }
                Err(refused) if may_pass(&refused) && !until.is_over() => {
                    say_once(asked_again(&refused));
                    until.pause().await;
                }
                Err(refused) => return Err(no_mail(&refused).into()),
            }
            patience = Patience::Restart(until);
        }
    }

    /// Returns once there is something, or once the time is over.
    async fn wait(
        &self,
        wait: &WaitForMail,
        until: Until,
        say_once: &mut impl FnMut(String),
    ) -> Result<(), CmdError> {
        let client = self.daemon.walkie_talkie();
        while !until.is_over() {
            let patience = Patience::Restart(until);
            let told = until_answered(BETWEEN_TRIES, patience, || client.wait_for_mail(wait));
            let told = match until {
                Until::ItIsThere => told.await,
                Until::Moment(moment) => match tokio::time::timeout_at(moment, told).await {
                    Ok(told) => told,
                    Err(_) => return Ok(()),
                },
            };
            let told = told.map_err(|untold| match untold {
                Untold::NotAsked(error) | Untold::MayBeDone(error) => self.unread(&error),
            })?;
            match told {
                Ok(Waited { arrived: true }) => return Ok(()),
                Ok(Waited { arrived: false }) => {}
                Err(refused) if may_pass(&refused) => {
                    say_once(asked_again(&refused));
                    until.pause().await;
                }
                Err(refused) => return Err(no_mail(&refused).into()),
            }
        }
        Ok(())
    }

    async fn check(&self, check: &Check, patience: Patience) -> Result<Checked, CmdError> {
        let checked = self.try_check(check, patience).await?;
        checked.map_err(|refused| no_mail(&refused).into())
    }

    /// The answer of the daemon, which may be that it cannot say.
    async fn try_check(
        &self,
        check: &Check,
        patience: Patience,
    ) -> Result<std::result::Result<Checked, CheckError>, CmdError> {
        let client = self.daemon.walkie_talkie();
        let checked = until_answered(BETWEEN_TRIES, patience, || client.check(check)).await;
        let checked = checked.map_err(|untold| match untold {
            Untold::NotAsked(error) => self.unread(&error),
            Untold::MayBeDone(error) => {
                let became = match has_them_again(check) {
                    Some(again) => format!("Messages may count as read: {again}."),
                    None => "Nothing was marked as read.".to_owned(),
                };
                CmdError::failed(format!("{} {became}", self.why(&error)))
            }
        })?;
        Ok(checked)
    }

    async fn list(&self, args: &RadioListArgs) -> Result<ListedSafehouses, CmdError> {
        let near = match &args.address {
            Some(_) => self.near().await,
            None => None,
        };
        let only = [
            (args.unread, Only::Unread),
            (args.waits_for_me, Only::WaitsForMe),
        ];
        let only = only.into_iter().filter(|(asked, _)| *asked);
        let list = ListSafehouses {
            of: (args.address.clone()).map(|typed| MessagesOf::Typed { typed, near }),
            only: only.map(|(_, only)| only).collect::<BTreeSet<_>>(),
            most: MOST_LISTED,
        };
        let listed = self.daemon.walkie_talkie().safehouses(&list).await;
        let listed = listed.map_err(|error| self.unread(&error))?;
        listed.map_err(|refused| CmdError::failed(format!("Nothing is listed: {refused}.")).into())
    }
}

/// Whether the daemon may say more the next time: one that just started may not know the addresses yet, and a disk may be
/// back.
fn may_pass(refused: &CheckError) -> bool {
    match refused {
        CheckError::AddressesNotKnown { .. } | CheckError::NotReadNow { .. } => true,
        CheckError::NoSuchQuestion { .. }
        | CheckError::NoAnswerComes { .. }
        | CheckError::NoAddress
        | CheckError::NotValid { .. }
        | CheckError::NotRead { .. } => false,
    }
}

fn asked_again(refused: &CheckError) -> String {
    format!("It is not known now whether mail came: {refused}. It is asked again until it is.")
}

/// That a check handed nothing over. Mail that could not be read may have come all the same.
fn no_mail(refused: &CheckError) -> CmdError {
    CmdError::failed(match refused {
        CheckError::AddressesNotKnown { .. }
        | CheckError::NotRead { .. }
        | CheckError::NotReadNow { .. } => {
            format!("It is not known whether mail came: {refused}.")
        }
        CheckError::NoSuchQuestion { .. }
        | CheckError::NoAnswerComes { .. }
        | CheckError::NoAddress
        | CheckError::NotValid { .. } => {
            format!("No mail came: {refused}.")
        }
    })
}

/// Whether a request was made before, by a command that did not learn what came of it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Tried {
    /// Its ID was given.
    Before,
    Never,
}

impl Tried {
    /// Whether an ID was given, and the ID to ask with.
    fn with(request: Option<String>) -> (Self, String) {
        match request {
            Some(request) => (Self::Before, request),
            None => (Self::Never, request_id()),
        }
    }
}

fn may_be_sent(why: &str, request: &str) -> CmdError {
    CmdError::failed(format!(
        "{why} It may have been sent. Run it again with --request {request}, which sends it once."
    ))
}

/// Why no answer came.
#[derive(Debug, PartialEq, Eq)]
enum Untold {
    /// The daemon did nothing.
    NotAsked(Unsent),
    /// This is why the last try has no answer.
    MayBeDone(Unsent),
}

/// How long a daemon that gives no answer is asked again.
#[derive(Debug, Clone, Copy)]
enum Patience {
    /// [`TRIES`] times.
    Tries,
    /// Until then: a daemon that was there may be starting again.
    Restart(Until),
}

/// Asks `ask` until the daemon answers or the `patience` ends, with `pause` between two tries.
async fn until_answered<T, F>(
    pause: Duration,
    patience: Patience,
    ask: impl Fn() -> F,
) -> std::result::Result<T, Untold>
where
    F: Future<Output = std::result::Result<T, Unsent>>,
{
    let again = ConstantBuilder::default().with_delay(pause);
    let again = match patience {
        Patience::Tries => again.with_max_times(TRIES - 1),
        Patience::Restart(_) => again.without_max_times(),
    };
    let is_over = || match patience {
        Patience::Tries => false,
        Patience::Restart(until) => until.is_over(),
    };
    let was_heard = Cell::new(false);
    let told = ask.retry(again).when(|error| match error {
        Unsent::Unanswered { .. } | Unsent::Unavailable { .. } => {
            was_heard.set(true);
            !is_over()
        }
        // The daemon that heard an earlier try stopped since, and may come back.
        Unsent::Unreachable => match patience {
            Patience::Tries => was_heard.get(),
            Patience::Restart(_) => !is_over(),
        },
        Unsent::Unreadable
        | Unsent::NotServed { .. }
        | Unsent::NotRead { .. }
        | Unsent::NotProven { .. } => false,
    });
    let was_said = Cell::new(false);
    let told = told.notify(|_, _| {
        if matches!(patience, Patience::Restart(_)) && !was_said.replace(true) {
            eprintln!("The daemon gives no answer. It is asked again until it does.");
        }
    });
    told.await.map_err(|error| match error {
        // An answer that cannot be read is one: the daemon did something.
        Unsent::Unanswered { .. } | Unsent::Unavailable { .. } | Unsent::Unreadable => {
            Untold::MayBeDone(error)
        }
        _ if was_heard.get() => Untold::MayBeDone(error),
        error => Untold::NotAsked(error),
    })
}

/// What a request is called, so that asking it again does nothing twice.
fn request_id() -> String {
    const CHARACTERS: &[u8] = b"abcdefghijklmnopqrstuvwxyz0123456789";
    let drawn = (0..8).map(|_| char::from(CHARACTERS[rand::random_range(0..CHARACTERS.len())]));
    format!("r-{}", drawn.collect::<String>())
}

/// Send a message.
pub async fn radio_send(args: RadioSendArgs) -> Result<(), CmdError> {
    let body = body(args.body, args.body_file)?;
    let radio = Radio::tuned(args.radio.daemon, Asks::from_env()?).await?;
    if radio.reader == Reader::Agent && args.kind == SentKind::Question {
        bail!(CmdError::failed(
            "Nothing was sent: an agent asks with `komrade radio ask --to <address> '<question>'`, which takes a body and \
             `--in` too."
        ));
    }
    let (tried, request) = Tried::with(args.request);
    let send = Send {
        request,
        near: radio.near().await,
        to: args.to,
        kind: match args.kind {
            SentKind::Note => SendKind::Note,
            SentKind::Question => SendKind::Question,
            SentKind::Escalation => SendKind::Escalation,
        },
        subject: MailText::new(args.subject),
        body: MailText::new(body),
        options: args
            .options
            .iter()
            .map(|it| choice(question::choice(it)))
            .collect(),
        r#in: args.within,
    };
    let sent = radio.send(&send, tried).await?;
    print(args.radio.output, &sent, || sent_line(&sent))
}

fn text(text: &questions::QuestionText) -> MailText {
    MailText::new(text.as_str())
}

/// What was typed for a question, as the mail has it, and the same for the three after it.
fn choice(typed: questions::Choice) -> Choice {
    Choice {
        answer: text(&typed.answer),
        leads_to: typed.leads_to.as_ref().map(text),
    }
}

fn mail_advice(typed: questions::Advice) -> Advice {
    match typed {
        questions::Advice::Recommends { answer, why } => Advice::Recommends {
            answer,
            why: why.as_ref().map(text).unwrap_or_default(),
        },
        questions::Advice::Nothing { why } => Advice::NoPreference { why: text(&why) },
        questions::Advice::Unknown => Advice::Unknown,
    }
}

fn undoing(typed: questions::Undoing) -> Undoing {
    match typed {
        questions::Undoing::CanBeUndone => Undoing::CanBeUndone,
        questions::Undoing::Final => Undoing::Final,
        questions::Undoing::Unknown => Undoing::Unknown,
    }
}

fn lacking(lacks: &Lacking) -> question::Lacking {
    match lacks {
        Lacking::WhatAnswersLeadTo { answers } => question::Lacking::WhatAnswersLeadTo {
            answers: answers.clone(),
        },
        Lacking::Advice => question::Lacking::Advice,
        Lacking::Unknown => question::Lacking::Unknown,
    }
}

/// Ask a question, and wait for the answer when that is asked for.
pub async fn radio_ask(args: RadioAskArgs) -> Result<Heard, CmdError> {
    let unclear = |error| CmdError::failed(format!("Nothing was sent: {error}."));
    let question = question::question(args.question).map_err(unclear)?;
    let options: Vec<_> = (args.asks.options.iter())
        .map(|it| question::choice(it))
        .collect();
    let advice = question::advice(&args.asks, &options).map_err(unclear)?;
    let body = body(args.body, args.body_file)?;
    let radio = Radio::tuned(args.radio.daemon, Asks::from_env()?).await?;
    let (tried, request) = Tried::with(args.request);
    let ask = Ask {
        request,
        to: args.to,
        instead_of: args.instead_of,
        question: MailText::new(question),
        body: MailText::new(body),
        r#in: args.within,
        options: options.into_iter().map(choice).collect(),
        advice: advice.map(mail_advice),
        undoing: question::undoing(&args.asks).map(undoing),
        holds_up: args.asks.holds_up.map(MailText::new),
        as_it_is: args.as_it_is.map(MailText::new),
    };
    let sent = radio.ask(&ask, tried).await?;
    if !args.waits.wait {
        print(args.radio.output, &sent, || asked_line(&sent))?;
        return Ok(Heard::Done);
    }
    // It is said before the wait, which may be stopped: the question is there whatever comes of it.
    match args.radio.output {
        TextOrJson::Text => println!("{}", asked_line(&sent)),
        TextOrJson::Json => eprintln!("{}", asked_line(&sent)),
    }
    let check = Check {
        request: request_id(),
        answer_to: Some(sent.id.clone()),
        then: Then::MarkRead,
        characters: CHARACTERS,
    };
    say_how_to_have_again(&check);
    let until = Until::after(args.waits.timeout);
    let checked = radio
        .check_until(&check, Patience::Restart(until), until, &on_standard_error)
        .await;
    let checked = match checked {
        Ok(checked) => checked,
        Err(error) => {
            if args.radio.output == TextOrJson::Json {
                let checked = None;
                print(TextOrJson::Json, &Asked { sent, checked }, String::new)?;
            }
            return Err(error);
        }
    };
    let heard = heard(&checked);
    let timeout = args.waits.timeout;
    let text = answer_text(&checked, &check, timeout, radio.reader, line_width());
    let checked = Some(checked);
    print(args.radio.output, &Asked { sent, checked }, || text)?;
    Ok(heard)
}

/// What a question that waited for its answer prints as one document.
#[derive(Debug, Serialize)]
struct Asked {
    sent: Sent,
    /// With no message when the time was over first, and missing when the daemon was not there to say.
    #[serde(skip_serializing_if = "Option::is_none")]
    checked: Option<Checked>,
}

/// Whether a check has anything to say but that there is no mail. What cannot be read stays there, and waiting on brings
/// nothing else of it.
fn has_something(checked: &Checked) -> bool {
    !checked.messages.is_empty() || !checked.unreadable.is_empty()
}

fn heard(checked: &Checked) -> Heard {
    match has_something(checked) {
        true => Heard::Done,
        false => Heard::NothingInTime,
    }
}

/// Say that a question of whoever asks needs no answer any more.
pub async fn radio_take_back(args: RadioTakeBackArgs) -> Result<(), CmdError> {
    let radio = Radio::tuned(args.radio.daemon, Asks::from_env()?).await?;
    let (tried, request) = Tried::with(args.request);
    let take = TakeBack {
        request,
        question: args.question,
        because: args.because.map(MailText::new),
    };
    let sent = radio.take_back(&take, tried).await?;
    print(args.radio.output, &sent, || {
        closed_line(&sent, "Nobody has to answer it any more")
    })
}

/// Say that whoever asks went on without the answer to a question of theirs, and with what.
pub async fn radio_went_on(args: RadioWentOnArgs) -> Result<(), CmdError> {
    let radio = Radio::tuned(args.radio.daemon, Asks::from_env()?).await?;
    let (tried, request) = Tried::with(args.request);
    let went_on = WentOn {
        request,
        question: args.question,
        with: MailText::new(args.with),
        took: args.took,
    };
    let sent = radio.went_on(&went_on, tried).await?;
    print(args.radio.output, &sent, || {
        closed_line(&sent, "It says what you went on with")
    })
}

/// Reply to a message.
pub async fn radio_reply(args: RadioReplyArgs) -> Result<(), CmdError> {
    let body = body(args.body, args.body_file)?;
    let radio = Radio::tuned(args.radio.daemon, Asks::from_env()?).await?;
    let (tried, request) = Tried::with(args.request);
    let reply = Reply {
        request,
        message: args.message,
        body: MailText::new(body),
    };
    let sent = radio.reply(&reply, tried).await?;
    print(args.radio.output, &sent, || sent_line(&sent))
}

/// Print the unread mail, and mark it read. Wait until there is some when that is asked for.
pub async fn radio_check(args: RadioCheckArgs) -> Result<Heard, CmdError> {
    let radio = Radio::tuned(args.radio.daemon, Asks::from_env()?).await?;
    let check = Check {
        request: args.request.unwrap_or_else(request_id),
        answer_to: None,
        then: if args.peek {
            Then::LeaveUnread
        } else {
            Then::MarkRead
        },
        characters: CHARACTERS,
    };
    say_how_to_have_again(&check);
    let checked = if args.waits.wait {
        let until = Until::after(args.waits.timeout);
        radio
            .check_until(&check, Patience::Tries, until, &on_standard_error)
            .await?
    } else {
        radio.check(&check, Patience::Tries).await?
    };
    print(args.radio.output, &checked, || {
        checked_text(&checked, &check, radio.reader, line_width())
    })?;
    Ok(if args.waits.wait {
        heard(&checked)
    } else {
        Heard::Done
    })
}

fn on_standard_error(what: &str) {
    eprintln!("{what}");
}

/// What is printed of `check` can be lost, by a pipe that ends early or a command that is killed, and counts as read then.
fn say_how_to_have_again(check: &Check) {
    if let Some(again) = has_them_again(check) {
        eprintln!("If the messages are lost, {again}.");
    }
}

/// List safehouses, and mark nothing.
pub async fn radio_list(args: RadioListArgs) -> Result<(), CmdError> {
    let radio = Radio::tuned(args.radio.daemon.clone(), Asks::from_env()?).await?;
    let listed = radio.list(&args).await?;
    if args.radio.output == TextOrJson::Json {
        return print(TextOrJson::Json, &listed, String::new);
    }
    if listed.safehouses.is_empty()
        && listed.unreadable.is_empty()
        && listed.workspace_not_known.is_none()
    {
        println!("No safehouse of {} to list.", listed.of);
        return Ok(());
    }
    let (above, below) = around_a_list(&listed, radio.reader);
    if let Some(above) = above {
        println!("{above}");
    }
    table(&listed, chrono::Utc::now(), line_width()).print();
    if let Some(below) = below {
        println!("{below}");
    }
    if listed.more {
        eprintln!("There are more than these {MOST_LISTED}.");
    }
    Ok(())
}

/// What stands above the rows of a list and below them, when there is something to say.
fn around_a_list(listed: &ListedSafehouses, reader: Reader) -> (Option<String>, Option<String>) {
    let above = match reader {
        // The subject of a question is the question itself.
        Reader::Agent if !listed.safehouses.is_empty() => {
            let openers = listed.safehouses.iter().map(|it| it.opened_by.written_by);
            Some(format!(
                "What follows \">\" is the subject, as whoever opened the safehouse wrote it.\n{}",
                what_mail_counts_for(openers.map(mail_writer))
            ))
        }
        Reader::Agent | Reader::Me => None,
    };
    let ids: Vec<_> = listed.unreadable.iter().map(ToString::to_string).collect();
    let mut below = Vec::new();
    if !ids.is_empty() {
        let ids = ids.join(", ");
        below.push(format!("The daemon cannot read {ids}. Its log says why."));
    }
    if let Some(WorkspaceNotKnown { reason }) = &listed.workspace_not_known {
        below.push(workspace_not_known(reason));
    }
    (above, (!below.is_empty()).then(|| below.join("\n")))
}

/// How the messages of `check` come again, once they count as read.
fn has_them_again(check: &Check) -> Option<String> {
    match check.then {
        Then::MarkRead => Some(format!(
            "`komrade radio check --request {}` has them again",
            check.request
        )),
        Then::LeaveUnread => None,
    }
}

/// Print one safehouse, and mark nothing.
pub async fn radio_show(args: RadioShowArgs) -> Result<(), CmdError> {
    let radio = Radio::tuned(args.radio.daemon, Asks::from_env()?).await?;
    let read = Read { of: args.safehouse };
    let read = radio.daemon.walkie_talkie().read(&read).await;
    let read = read
        .map_err(|error| radio.unread(&error))?
        .map_err(|refused| CmdError::failed(format!("Nothing is shown: {refused}.")))?;
    print(args.radio.output, &read, || {
        let heading = format!("{} in {}.", messages(read.messages.len()), read.id);
        mail_text(&heading, &to_read(&read.messages, &[]), line_width())
    })
}

fn print<T: Serialize>(
    output: TextOrJson,
    answer: &T,
    text: impl FnOnce() -> String,
) -> Result<(), CmdError> {
    let printed = match output {
        TextOrJson::Text => text(),
        TextOrJson::Json => serde_json::to_string_pretty(answer)
            .or_raise(|| CmdError::failed("Failed to print the answer"))?,
    };
    println!("{printed}");
    Ok(())
}

pub(super) fn body(text: Option<String>, file: Option<PathBuf>) -> Result<String, CmdError> {
    let Some(file) = file else {
        return Ok(text.unwrap_or_default());
    };
    let read = if file.as_os_str() == "-" {
        let mut text = String::new();
        let read = std::io::stdin().read_to_string(&mut text);
        read.map(|_| text)
    } else {
        std::fs::read_to_string(&file)
    };
    read.map_err(|error| {
        let file = file.display();
        CmdError::failed(format!(
            "Nothing was sent: the body cannot be read from `{file}`: {error}"
        ))
        .into()
    })
}

/// The facts first, and the theme only closes them: an agent reads this line too.
fn sent_line(sent: &Sent) -> String {
    let Sent {
        id,
        to,
        reaches,
        closes,
        ..
    } = sent;
    if let Some(question) = closes {
        let who_reads = match reaches {
            Reaches::SessionEnded { .. } => {
                " That session ended, so the user alone can read the answer."
            }
            Reaches::SessionWithoutAddress { .. } => {
                " That session has no address now, and finds the answer once it has one again."
            }
            Reaches::Me
            | Reaches::Session { .. }
            | Reaches::NobodyYet
            | Reaches::WorkspaceEnded
            | Reaches::NotKnown
            | Reaches::Unknown => "",
        };
        return format!("Answered {question} with {id}, to {to}.{who_reads} Over and out.");
    }
    match reaches {
        Reaches::Me | Reaches::Unknown => format!("Sent to {to}: {id}. Over."),
        Reaches::Session { session } if matches!(to, Address::Workspace { .. }) => {
            format!("Sent to {to}: {id}, which {session} reads when it checks its mail. Over.")
        }
        Reaches::Session { .. } => {
            format!("Sent to {to}: {id}, which is read when that session checks its mail. Over.")
        }
        Reaches::SessionEnded { .. } => {
            format!("Sent to {to}: {id}. That session ended, so the user alone can read it. Over.")
        }
        Reaches::SessionWithoutAddress { .. } => format!(
            "Sent to {to}: {id}. That session has no address now, and finds it once it has one again. Over."
        ),
        Reaches::NobodyYet => {
            format!(
                "Sent to {to}: {id}. No main session is known there yet, so it waits for one. Over."
            )
        }
        Reaches::WorkspaceEnded => {
            format!(
                "Sent to {to}: {id}. That workspace ended, so the user alone can read it. Over."
            )
        }
        Reaches::NotKnown => {
            format!("Sent to {to}: {id}. Who reads mail there is not known now. Over.")
        }
    }
}

/// What is said of a question that was sent, which may have closed another one.
fn asked_line(sent: &Sent) -> String {
    let question = Sent {
        closes: None,
        ..sent.clone()
    };
    let line = sent_line(&question);
    match &sent.closes {
        Some(replaced) => format!("{line}\nIt takes the place of {replaced}, which is closed."),
        None => line,
    }
}

/// What is said of what closed a question of whoever sent it.
fn closed_line(sent: &Sent, means: &str) -> String {
    let Sent { id, to, closes, .. } = sent;
    let question = match closes {
        Some(question) => question.to_string(),
        None => "the question".to_owned(),
    };
    format!("Closed {question} with {id}, to {to}. {means}. Over and out.")
}

fn messages(count: usize) -> String {
    match count {
        1 => "1 message".to_owned(),
        count => format!("{count} messages"),
    }
}

/// The answer that `check` waited for, or that there was none in the time that was given.
fn answer_text(
    checked: &Checked,
    check: &Check,
    timeout: Option<Duration>,
    reader: Reader,
    width: LineWidth,
) -> String {
    if has_something(checked) {
        return checked_text(checked, check, reader, width);
    }
    let after = timeout.map(|it| format!(" after {}", humantime::format_duration(it)));
    let mut lines = vec![format!(
        "No answer{}. The question stays open, and the answer comes with `komrade radio check`.",
        after.unwrap_or_default()
    )];
    lines.extend(notes(checked));
    lines.join("\n")
}

/// What there is to say of a check that was handed nothing, before it waits: mail that it does not hear of is not waited
/// for in silence. An answer comes to whoever asked, whatever becomes of the mail of their workspace.
fn before_waiting(checked: &Checked, check: &Check) -> String {
    match check.answer_to {
        Some(_) => String::new(),
        None => notes(checked).join("\n"),
    }
}

/// What there is to say of a check next to its messages.
fn notes(checked: &Checked) -> Vec<String> {
    let mut notes = Vec::new();
    if !checked.unreadable.is_empty() {
        let ids: Vec<_> = checked.unreadable.iter().map(ToString::to_string).collect();
        let more = match checked.more_unreadable {
            0 => String::new(),
            more => format!(" and {more} more"),
        };
        notes.push(format!(
            "The daemon cannot read {}{more}, which stay unread. Its log says why.",
            ids.join(", ")
        ));
    }
    if let Some(not_marked) = &checked.not_marked {
        notes.push(format!(
            "These messages stay unread, and come again: {}.",
            not_marked.reason
        ));
    }
    if let Some(WorkspaceNotKnown { reason }) = &checked.workspace_not_known {
        notes.push(workspace_not_known(reason));
    }
    if let Some(WaitsForMain { workspace, unread }) = &checked.waits_for_main {
        let count = messages(*unread);
        let waits = if *unread == 1 { "waits" } else { "wait" };
        notes.push(format!(
            "{count} to {workspace} {waits} for its main session, and none is known yet."
        ));
    }
    if checked.left > 0 {
        notes.push(format!(
            "{} more unread: the next `komrade radio check` has them.",
            checked.left
        ));
    }
    notes
}

fn checked_text(checked: &Checked, check: &Check, reader: Reader, width: LineWidth) -> String {
    let address = &checked.address;
    let notes = notes(checked);
    let has_none = checked.messages.is_empty();
    let text = match reader {
        // It is silent only when nothing at all is unread.
        Reader::Me if has_none && notes.is_empty() => {
            return format!("Radio silence. No unread mail for {address}.");
        }
        _ if has_none && notes.is_empty() => return format!("No unread mail for {address}."),
        _ => {
            let count = messages(checked.messages.len());
            let heading = match has_them_again(check) {
                Some(again) if !has_none => format!("{count} for {address}. {again}."),
                _ => format!("{count} for {address}."),
            };
            mail_text(
                &heading,
                &to_read(&checked.messages, &checked.closed),
                width,
            )
        }
    };
    if notes.is_empty() {
        return text;
    }
    format!("{text}\n\n{}", notes.join("\n"))
}

fn workspace_not_known(reason: &str) -> String {
    format!(
        "Whether there is mail to the workspace of this session too is not known now: {reason}."
    )
}

/// Those of `messages` that are `closed` say so. Whoever reads a safehouse sees there what closed a question.
pub(crate) fn to_read<'a>(messages: &'a [Message], closed: &[MessageId]) -> Vec<MailToRead<'a>> {
    let to_read = messages.iter().map(|message| MailToRead {
        id: message.id.to_string(),
        safehouse: message.safehouse.to_string(),
        kind: message.kind.to_string(),
        in_reply_to: message.in_reply_to.as_ref().map(ToString::to_string),
        instead_of: message.instead_of.as_ref().map(ToString::to_string),
        asked_by: message.asked_by.as_ref().map(ToString::to_string),
        from: message.from.to_string(),
        by: mail_writer(message.written_by),
        to: message.to.to_string(),
        sent_at: message
            .sent_at
            .with_timezone(&chrono::Local)
            .format("%Y-%m-%d %H:%M")
            .to_string(),
        subject: message.subject.as_ref().map(MailText::as_str),
        body: message.body.as_str(),
        asks: asks_to_read(message),
        is_closed: closed.contains(&message.id),
        cut_of: message.cut.map(|cut| cut.of),
    });
    to_read.collect()
}

fn asks_to_read(message: &Message) -> AsksToRead<'_> {
    let Some(asks) = &message.asks else {
        return AsksToRead::default();
    };
    let options = asks.options.iter().map(|it| ChoiceToRead {
        answer: it.answer.as_str(),
        leads_to: it.leads_to.as_ref().map(MailText::as_str),
    });
    AsksToRead {
        options: options.collect(),
        advice: asks.advice.as_ref().map(|advice| match advice {
            Advice::Recommends { answer, why } => AdviceToRead::Recommends {
                answer: *answer,
                why: why.as_str(),
            },
            Advice::NoPreference { why } => AdviceToRead::NoPreference { why: why.as_str() },
            Advice::Unknown => AdviceToRead::Unknown,
        }),
        undoing: asks.undoing.map(|undoing| match undoing {
            Undoing::CanBeUndone => UndoingToRead::CanBeUndone,
            Undoing::Final => UndoingToRead::Final,
            Undoing::Unknown => UndoingToRead::Unknown,
        }),
        holds_up: asks.holds_up.as_ref().map(MailText::as_str),
        as_it_is: asks.as_it_is.as_ref().map(MailText::as_str),
    }
}

fn mail_writer(written_by: Writer) -> MailWriter {
    match written_by {
        Writer::Agent => MailWriter::Agent,
        Writer::User => MailWriter::User,
        Writer::Unknown => MailWriter::Unknown,
    }
}

/// As wide as the terminal that reads the lines, when one does.
fn line_width() -> LineWidth {
    if !std::io::stdout().is_terminal() {
        return LineWidth::Any;
    }
    match ratatui::crossterm::terminal::size() {
        Ok((columns, _)) => LineWidth::Columns(columns.into()),
        Err(_) => LineWidth::Any,
    }
}

fn table(listed: &ListedSafehouses, now: Timestamp, width: LineWidth) -> Table {
    const HEADERS: [&str; 6] = ["SAFEHOUSE", "WAITS", "WITH", "LAST", "OPENED BY", "SUBJECT"];
    let facts = listed.safehouses.iter().map(|safehouse| {
        [
            safehouse.id.to_string(),
            waits(safehouse),
            with(safehouse, &listed.of),
            ago(now - safehouse.last_at),
            opened_by(&safehouse.opened_by),
        ]
    });
    let facts: Vec<_> = facts.collect();
    let room = match width {
        LineWidth::Any => LineWidth::Any,
        LineWidth::Columns(columns) => {
            let widest = |column: usize| {
                let cells = facts.iter().map(|facts| facts[column].len());
                cells.chain([HEADERS[column].len()]).max().unwrap_or(0) + BETWEEN_COLUMNS
            };
            let used: usize = (0..HEADERS.len() - 1).map(widest).sum();
            // Facts that are wider than the terminal go on in its next line, and leave the rest of that one.
            LineWidth::Columns(columns - used.checked_rem(columns).unwrap_or(0))
        }
    };
    let rows = facts.into_iter().zip(&listed.safehouses);
    rows.fold(
        Table::new().headers(HEADERS.to_vec()),
        |table, (facts, safehouse)| {
            let mut row = facts.to_vec();
            row.push(quoted_cell(safehouse.subject.as_str(), room));
            table.row(row)
        },
    )
}

/// The spaces that a [`Table`] has between two columns.
const BETWEEN_COLUMNS: usize = 2;

fn waits(safehouse: &ListedSafehouse) -> String {
    let question = safehouse.open_question.is_some();
    match (question, safehouse.unread) {
        (true, _) => "question".to_owned(),
        (false, 0) => "-".to_owned(),
        (false, unread) => format!("{unread} unread"),
    }
}

/// Whose words the subject is.
fn opened_by(opener: &Opener) -> String {
    format!("{} ({})", opener.from, mail_writer(opener.written_by))
}

/// Everybody in it but the one whose list it is.
fn with(safehouse: &ListedSafehouse, own: &Address) -> String {
    let others = safehouse.with.iter().filter(|it| *it != own);
    let others: Vec<_> = others.map(ToString::to_string).collect();
    others.join(", ")
}

pub fn ago(since: chrono::TimeDelta) -> String {
    match since.num_minutes() {
        ..1 => "now".to_owned(),
        minutes @ 1..60 => format!("{minutes}m ago"),
        minutes @ 60..1440 => format!("{}h ago", minutes / 60),
        minutes => format!("{}d ago", minutes / 1440),
    }
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;
    use std::collections::BTreeMap;
    use std::path::Path;

    use komrade_control_api::{Actor, RunId, Token};
    use komrade_control_server::{
        ControlPlane as Plane, ControlServer, ControlServerConfiguration, FeatureServer, MayFollow,
        NotProven, Proofs, Publisher, Reply as Answered, SnapshotResult,
    };
    use komrade_sessions_client::Place;
    use komrade_walkie_talkie::{
        AddressBook, Addresses, AddressesError, AgentProcess, Agents, KnownProject, KnownWorkspace,
        KnownWorkspaces, MailStores, MemoryMailStore, Placed, Speaks, Stands,
    };
    use komrade_walkie_talkie_api::{MyMail, MyMailChange, WalkieTalkie, WalkieTalkieOperation};
    use komrade_walkie_talkie_client::{Kind, ListError, NotMarked};
    use komrade_walkie_talkie_server::{WalkieTalkieContext, WalkieTalkieServer};

    use super::*;
    use crate::local_daemon::fake::{Answers, FakeDaemon, Mail, session_in};
    use crate::local_daemon::tests::{OlderDaemon, at, soon};

    const MAIN: &str = "login@kp/main";

    fn text(text: &str) -> MailText {
        MailText::new(text)
    }

    fn message() -> Message {
        Message {
            id: "msg-7f3a9c-813".parse().unwrap(),
            safehouse: "sh-7f3a9c-813".parse().unwrap(),
            kind: Kind::Note,
            from: "claude@kp/api".parse().unwrap(),
            written_by: Writer::Agent,
            to: MAIN.parse().unwrap(),
            in_reply_to: None,
            instead_of: None,
            asked_by: None,
            subject: Some(text("The port is 7001")),
            body: MailText::default(),
            asks: None,
            sent_at: Timestamp::UNIX_EPOCH,
            cut: None,
        }
    }

    fn opener(from: &str, written_by: Writer) -> Opener {
        Opener {
            from: from.parse().unwrap(),
            written_by,
        }
    }

    fn checked(messages: Vec<Message>) -> Checked {
        Checked {
            address: MAIN.parse().unwrap(),
            messages,
            closed: vec![],
            unreadable: vec![],
            more_unreadable: 0,
            left: 0,
            not_marked: None,
            workspace_not_known: None,
            waits_for_main: None,
        }
    }

    fn sent(to: &str, reaches: Reaches) -> Sent {
        Sent {
            id: "msg-7f3a9c-813".parse().unwrap(),
            safehouse: "sh-7f3a9c-813".parse().unwrap(),
            to: to.parse().unwrap(),
            reaches,
            closes: None,
        }
    }

    fn note() -> Send {
        Send {
            request: "r-8f2k1q9z".to_owned(),
            to: "claude@api".to_owned(),
            kind: SendKind::Note,
            subject: text("The port is 7001"),
            body: MailText::default(),
            options: vec![],
            near: None,
            r#in: None,
        }
    }

    fn check() -> Check {
        Check {
            request: "r-0d4f7b12".to_owned(),
            answer_to: None,
            then: Then::MarkRead,
            characters: CHARACTERS,
        }
    }

    fn daemon(mail: Mail) -> FakeDaemon {
        let workspace = "kp/main".parse().unwrap();
        FakeDaemon::with(Answers {
            session: session_in(Place::Workspace { workspace }),
            mail: Some(mail),
            ..Answers::default()
        })
    }

    async fn tuned(daemon: &FakeDaemon, asks: Asks) -> Radio {
        soon(Radio::tuned(daemon.socket(), asks)).await.unwrap()
    }

    fn as_session() -> Asks {
        Asks::AsSession("a1b2c3d4".into())
    }

    #[test]
    fn a_sent_message_says_who_reads_it() {
        let session = Reaches::Session {
            session: "claude@kp/api".parse().unwrap(),
        };

        assert_eq!(
            sent_line(&sent("claude@kp/api", session)),
            "Sent to claude@kp/api: msg-7f3a9c-813, which is read when that session checks its mail. Over."
        );
        assert_eq!(
            sent_line(&sent("tom", Reaches::Me)),
            "Sent to tom: msg-7f3a9c-813. Over."
        );
        assert_eq!(
            sent_line(&sent("kp/docs", Reaches::NobodyYet)),
            "Sent to kp/docs: msg-7f3a9c-813. No main session is known there yet, so it waits for one. Over."
        );
        let main = Reaches::Session {
            session: "claude@kp/docs".parse().unwrap(),
        };
        assert_eq!(
            sent_line(&sent("kp/docs", main)),
            "Sent to kp/docs: msg-7f3a9c-813, which claude@kp/docs reads when it checks its mail. Over."
        );
    }

    #[test]
    fn an_answer_that_closes_a_question_ends_the_exchange() {
        let session = || "claude@kp/api".parse().unwrap();
        let answered = |reaches| Sent {
            closes: Some("msg-7f3a9c-809".parse().unwrap()),
            ..sent("claude@kp/api", reaches)
        };

        assert_eq!(
            sent_line(&answered(Reaches::Session { session: session() })),
            "Answered msg-7f3a9c-809 with msg-7f3a9c-813, to claude@kp/api. Over and out."
        );
        assert_eq!(
            sent_line(&answered(Reaches::SessionEnded { session: session() })),
            "Answered msg-7f3a9c-809 with msg-7f3a9c-813, to claude@kp/api. That session ended, so the user alone can \
             read the answer. Over and out."
        );
        let without = Reaches::SessionWithoutAddress { session: session() };
        assert_eq!(
            sent_line(&answered(without)),
            "Answered msg-7f3a9c-809 with msg-7f3a9c-813, to claude@kp/api. That session has no address now, and \
             finds the answer once it has one again. Over and out."
        );
        let later = sent(
            "claude@kp/api",
            Reaches::SessionEnded { session: session() },
        );
        assert_eq!(
            sent_line(&later),
            "Sent to claude@kp/api: msg-7f3a9c-813. That session ended, so the user alone can read it. Over."
        );
    }

    #[tokio::test]
    async fn a_reply_and_a_question_go_out_with_a_request_that_finds_out_what_became_of_them() {
        let (request, reason) = ("r-8f2k1q9z".to_owned(), "the disk is gone".to_owned());
        let torn = daemon(Mail {
            sent: Err(SendError::NotKept { request, reason }),
            ..Mail::default()
        });
        let radio = tuned(&torn, as_session()).await;
        let ask = Ask {
            request: "r-8f2k1q9z".to_owned(),
            question: text("Which base?"),
            ..question()
        };
        let reply = Reply {
            request: "r-8f2k1q9z".to_owned(),
            message: "813".parse().unwrap(),
            body: text("On main."),
        };

        let asked = soon(radio.ask(&ask, Tried::Never)).await;
        let replied = soon(radio.reply(&reply, Tried::Never)).await;

        for refused in [asked, replied] {
            is_said_to_be_maybe_sent(&refused.unwrap_err(), "the disk is gone");
        }
        let sent = torn.asked();
        assert!(sent[0].starts_with("login@kp/main: {"), "{sent:?}");
        assert!(sent[0].contains(r#""question":"Which base?""#), "{sent:?}");
        assert!(sent[1].contains(r#""message":"813""#), "{sent:?}");
    }

    #[tokio::test]
    async fn a_question_that_goes_back_says_that_nothing_was_sent_and_what_to_say() {
        let lacks = vec![
            Lacking::WhatAnswersLeadTo { answers: vec![1] },
            Lacking::Advice,
        ];
        let goes_back = SendError::GoesBack { lacks };
        let options = (Field::Options, "answers 1 and 2 are the same".to_owned());
        let answered = SendError::Answered {
            question: "msg-7f3a9c-813".parse().unwrap(),
            answer: "msg-7f3a9c-815".parse().unwrap(),
        };
        for (refused, says) in [
            (answered, "`komrade radio show msg-7f3a9c-815`"),
            (
                SendError::StaysFinal {
                    question: "msg-7f3a9c-813".parse().unwrap(),
                },
                "Ask again with `--final`",
            ),
            (goes_back.clone(), "`--recommend '<answer>: <why>'`"),
            (goes_back, "`--as-it-is '<why>'`"),
            (
                SendError::NotValid {
                    field: options.0,
                    reason: options.1,
                },
                r"is written `\: `",
            ),
        ] {
            let daemon = daemon(Mail {
                sent: Err(refused),
                ..Mail::default()
            });
            let radio = tuned(&daemon, as_session()).await;
            let said = soon(radio.ask(&question(), Tried::Never)).await;
            let said = said.unwrap_err().to_string();
            assert!(said.starts_with("Nothing was sent: "), "{said}");
            assert!(said.contains(says), "{said}");
        }
    }

    #[test]
    fn what_closed_a_question_is_said_and_never_as_its_answer() {
        let sent = Sent {
            closes: Some("msg-7f3a9c-815".parse().unwrap()),
            ..sent("tom", Reaches::Me)
        };

        let better = asked_line(&sent);
        let taken = closed_line(&sent, "Nobody has to answer it any more");

        assert!(better.starts_with("Sent to tom"), "{better}");
        let replaced = "It takes the place of msg-7f3a9c-815, which is closed.";
        assert!(better.ends_with(replaced), "{better}");
        assert!(taken.starts_with("Closed msg-7f3a9c-815 with "), "{taken}");
        assert!(!taken.contains("nswered"), "{taken}");
    }

    #[test]
    fn silence_is_said_to_me_in_the_theme_and_to_an_agent_plainly() {
        let none = checked(vec![]);

        assert_eq!(
            checked_text(&none, &check(), Reader::Me, LineWidth::Any),
            "Radio silence. No unread mail for login@kp/main."
        );
        assert_eq!(
            checked_text(&none, &check(), Reader::Agent, LineWidth::Any),
            "No unread mail for login@kp/main."
        );
    }

    #[test]
    fn mail_that_did_not_come_whole_is_never_silence() {
        let torn = Checked {
            unreadable: vec!["msg-7f3a9c-812".parse().unwrap()],
            ..checked(vec![])
        };
        let much_torn = Checked {
            more_unreadable: 61,
            ..torn.clone()
        };
        let more = Checked {
            left: 3,
            not_marked: Some(NotMarked {
                reason: "the disk is full".to_owned(),
            }),
            ..checked(vec![message()])
        };

        let without_workspace = Checked {
            workspace_not_known: Some(WorkspaceNotKnown {
                reason: "it is torn".to_owned(),
            }),
            ..checked(vec![])
        };

        let without_main = Checked {
            waits_for_main: Some(WaitsForMain {
                workspace: "kp/main".parse().unwrap(),
                unread: 2,
            }),
            ..checked(vec![])
        };

        let waits = checked_text(&without_main, &check(), Reader::Me, LineWidth::Any);
        assert!(!waits.contains("silence"), "{waits}");
        let said = "2 messages to kp/main wait for its main session, and none is known yet.";
        assert!(waits.ends_with(said), "{waits}");
        let without = checked_text(&without_workspace, &check(), Reader::Agent, LineWidth::Any);
        assert!(without.contains("not known now: it is torn."), "{without}");
        let torn = checked_text(&torn, &check(), Reader::Me, LineWidth::Any);
        assert!(!torn.contains("silence"), "{torn}");
        assert!(torn.contains("cannot read msg-7f3a9c-812, which"), "{torn}");
        let much_torn = checked_text(&much_torn, &check(), Reader::Agent, LineWidth::Any);
        assert!(
            much_torn.contains("cannot read msg-7f3a9c-812 and 61 more, which"),
            "{much_torn}"
        );
        let more = checked_text(&more, &check(), Reader::Agent, LineWidth::Any);
        assert!(
            more.starts_with(
                "1 message for login@kp/main. `komrade radio check --request r-0d4f7b12` has them again.\n"
            ),
            "{more}"
        );
        assert!(more.contains("\n> The port is 7001\n"), "{more}");
        assert!(more.contains("come again: the disk is full."), "{more}");
        assert!(more.contains("3 more unread"), "{more}");
    }

    #[test]
    fn a_list_says_what_waits_and_who_else_is_in_it() {
        let safehouse = |open_question: Option<&str>, unread, minutes| ListedSafehouse {
            id: "sh-7f3a9c-813".parse().unwrap(),
            subject: text("Which base?"),
            opened_by: opener("claude@kp/api", Writer::Agent),
            with: vec!["claude@kp/api".parse().unwrap(), "tom".parse().unwrap()],
            messages: 1,
            unread,
            open_question: open_question.map(|it| it.parse().unwrap()),
            last_at: Timestamp::UNIX_EPOCH - chrono::TimeDelta::minutes(minutes),
            last: None,
        };
        let listed = ListedSafehouses {
            of: "tom".parse().unwrap(),
            safehouses: vec![
                safehouse(Some("msg-7f3a9c-813"), 1, 2),
                safehouse(None, 2, 180),
                safehouse(None, 0, 3000),
            ],
            unreadable: vec![],
            more: false,
            workspace_not_known: None,
        };

        let table = table(&listed, Timestamp::UNIX_EPOCH, LineWidth::Any);

        let row = |waits: &str, last: &str| {
            let row = [
                "sh-7f3a9c-813",
                waits,
                "claude@kp/api",
                last,
                "claude@kp/api (an agent)",
                "> Which base?",
            ];
            row.map(str::to_owned).to_vec()
        };
        assert_eq!(
            table.rows,
            [
                row("question", "2m ago"),
                row("2 unread", "3h ago"),
                row("-", "2d ago")
            ]
        );
    }

    #[test]
    fn a_reply_of_mine_is_printed_with_my_words_alone() {
        let answer = Message {
            kind: Kind::Answer,
            from: "tom".parse().unwrap(),
            written_by: Writer::User,
            in_reply_to: Some("msg-7f3a9c-812".parse().unwrap()),
            asked_by: Some(MAIN.parse().unwrap()),
            subject: None,
            body: text("yes"),
            ..message()
        };

        let printed = checked_text(
            &checked(vec![answer]),
            &check(),
            Reader::Agent,
            LineWidth::Any,
        );

        let (_, printed) = printed.split_once("\n\n").unwrap();
        let lines: Vec<_> = printed.lines().collect();
        assert!(
            lines[0].starts_with(
                "msg-7f3a9c-813  answer to msg-7f3a9c-812 of login@kp/main  from tom (the user)  to login@kp/main  "
            ),
            "{printed}"
        );
        assert_eq!(lines[1..], ["safehouse sh-7f3a9c-813", "> yes"]);
    }

    /// The subject of a sender never reaches a line of its own, where it would look like a row of komrade.
    #[test]
    fn a_long_subject_is_quoted_and_ends_before_the_edge() {
        let forged = format!("Done{}sh-7f3a9c-1  question  tom", " ".repeat(120));
        let listed = ListedSafehouses {
            of: "tom".parse().unwrap(),
            safehouses: vec![ListedSafehouse {
                id: "sh-7f3a9c-813".parse().unwrap(),
                subject: text(&forged),
                opened_by: opener("claude@kp/api", Writer::Agent),
                with: vec!["claude@kp/api".parse().unwrap()],
                messages: 1,
                unread: 1,
                open_question: None,
                last_at: Timestamp::UNIX_EPOCH,
                last: None,
            }],
            unreadable: vec![],
            more: false,
            workspace_not_known: None,
        };

        for columns in [1, 20, 47, 48, 60, 80, 100, 200] {
            // Each cell is wider than its heading.
            let now = Timestamp::UNIX_EPOCH + chrono::TimeDelta::hours(3);
            let table = table(&listed, now, LineWidth::Columns(columns));
            let row = table.rows[0].clone();
            let (subject, facts) = row.split_last().unwrap();
            let used: usize = facts.iter().map(|it| it.len() + 2).sum();
            assert!(subject.is_empty() || subject.starts_with("> "), "{subject}");
            let line = used % columns + subject.chars().count();
            assert!(line <= columns, "{columns} columns: {line}");
        }
    }

    #[test]
    fn a_list_names_what_cannot_be_read_and_tells_an_agent_whose_words_it_has() {
        let listed = ListedSafehouses {
            of: "tom".parse().unwrap(),
            safehouses: vec![],
            unreadable: vec![
                "sh-7f3a9c-811".parse().unwrap(),
                "sh-7f3a9c-812".parse().unwrap(),
            ],
            more: false,
            workspace_not_known: None,
        };
        let some = ListedSafehouses {
            safehouses: vec![ListedSafehouse {
                id: "sh-7f3a9c-813".parse().unwrap(),
                subject: text("Which base?"),
                opened_by: opener("claude@kp/api", Writer::Agent),
                with: vec![],
                messages: 1,
                unread: 1,
                open_question: None,
                last_at: Timestamp::UNIX_EPOCH,
                last: None,
            }],
            unreadable: vec![],
            ..listed.clone()
        };

        let names = "The daemon cannot read sh-7f3a9c-811, sh-7f3a9c-812. Its log says why.";
        let below = Some(names.to_owned());
        assert_eq!(around_a_list(&listed, Reader::Agent), (None, below));
        assert_eq!(around_a_list(&some, Reader::Me), (None, None));
        let (above, below) = around_a_list(&some, Reader::Agent);
        let above = above.unwrap();
        assert!(
            above.contains("as whoever opened the safehouse wrote it"),
            "{above}"
        );
        let counts_for = what_mail_counts_for([MailWriter::Agent]);
        assert!(above.ends_with(&counts_for), "{above}");
        assert_eq!(below, None);
    }

    #[tokio::test]
    async fn no_answer_is_asked_for_again_and_never_taken_for_nothing_done() {
        let unanswered = || Unsent::Unanswered {
            feature: "walkie-talkie",
            operation: "send",
        };
        let asked = async |answers: Vec<std::result::Result<u8, Unsent>>| {
            let answers = RefCell::new(answers.into_iter());
            let told = until_answered(Duration::ZERO, Patience::Tries, || {
                let answer = answers.borrow_mut().next().expect("no more tries");
                async { answer }
            });
            let told = told.await;
            (told, answers.borrow().len())
        };

        let later = asked(vec![Err(unanswered()), Err(Unsent::Unreachable), Ok(7)]).await;
        assert_eq!(later, (Ok(7), 0));
        let never = asked(vec![
            Err(unanswered()),
            Err(Unsent::Unreachable),
            Err(unanswered()),
        ]);
        assert_eq!(never.await, (Err(Untold::MayBeDone(unanswered())), 0));
        let not_there = asked(vec![Err(Unsent::Unreachable), Ok(7)]).await;
        let not_asked = Err(Untold::NotAsked(Unsent::Unreachable));
        assert_eq!(not_there, (not_asked, 1), "nothing was asked of it");
        let unavailable = || Unsent::Unavailable {
            feature: "walkie-talkie",
        };
        let back = asked(vec![Err(unavailable()), Ok(7)]).await;
        assert_eq!(back, (Ok(7), 0), "the feature may be back");
        let unreadable = asked(vec![Err(Unsent::Unreadable), Ok(7)]).await;
        let may_be_done = Err(Untold::MayBeDone(Unsent::Unreadable));
        assert_eq!(unreadable, (may_be_done, 1), "the daemon did something");
    }

    #[tokio::test]
    async fn a_message_goes_out_as_whoever_asks_and_a_refusal_says_that_nothing_was_sent() {
        let refused = SendError::UnknownAddress {
            address: "claude@apy".to_owned(),
            nearest: vec!["claude@kp/api".parse().unwrap()],
        };
        let served = daemon(Mail {
            sent: Ok(sent("tom", Reaches::Me)),
            ..Mail::default()
        });
        let refusing = daemon(Mail {
            sent: Err(refused),
            ..Mail::default()
        });

        for asks in [as_session(), Asks::Me] {
            soon(tuned(&served, asks).await.send(&note(), Tried::Never))
                .await
                .unwrap();
        }
        let refused = soon(tuned(&refusing, Asks::Me).await.send(&note(), Tried::Never)).await;

        let asked = served.asked();
        assert!(asked[0].starts_with("login@kp/main: {"), "{asked:?}");
        assert!(asked[0].contains(r#""request":"r-8f2k1q9z""#), "{asked:?}");
        assert!(asked[1].starts_with("me: {"), "{asked:?}");
        assert_eq!(
            refused.unwrap_err().to_string(),
            "Nothing was sent: mail cannot be sent to `claude@apy`. There is: `claude@kp/api`."
        );
    }

    #[tokio::test]
    async fn a_message_that_an_earlier_try_may_have_sent_is_not_said_to_be_unsent() {
        let (request, reason) = ("r-8f2k1q9z".to_owned(), "the disk is gone".to_owned());
        for refusal in [
            SendError::EarlierNotRead {
                request: request.clone(),
                reason: reason.clone(),
            },
            SendError::NotKept { request, reason },
        ] {
            let torn = daemon(Mail {
                sent: Err(refusal),
                ..Mail::default()
            });

            let refused = soon(tuned(&torn, as_session()).await.send(&note(), Tried::Never)).await;

            is_said_to_be_maybe_sent(&refused.unwrap_err(), "the disk is gone");
        }
    }

    /// The same request would be refused each time, and another one would send the message twice.
    #[tokio::test]
    async fn an_earlier_message_that_is_damaged_is_said_to_be_sent_and_no_request_is_advised() {
        let refused = async |refusal| {
            let torn = daemon(Mail {
                sent: Err(refusal),
                ..Mail::default()
            });
            let sent = soon(
                tuned(&torn, as_session())
                    .await
                    .send(&note(), Tried::Before),
            )
            .await;
            sent.unwrap_err().to_string()
        };
        let reason = || "its text is cut off".to_owned();

        let earlier = refused(SendError::EarlierDamaged {
            request: "r-8f2k1q9z".to_owned(),
            reason: reason(),
        });
        let earlier = earlier.await;
        let another = refused(SendError::NotRead { reason: reason() }).await;

        assert!(earlier.starts_with("A message was sent"), "{earlier}");
        assert!(earlier.contains(&reason()), "{earlier}");
        assert!(!earlier.contains("--request"), "{earlier}");
        assert!(another.starts_with("Nothing was sent: "), "{another}");
        assert!(!another.contains("--request"), "{another}");
    }

    /// With `why`, and with the request that finds out.
    fn is_said_to_be_maybe_sent(refused: &CmdError, why: &str) {
        let refused = refused.to_string();
        assert!(refused.contains(why), "{refused}");
        assert!(!refused.contains("Nothing was sent"), "{refused}");
        assert!(refused.contains("may have been sent"), "{refused}");
        assert!(refused.contains("--request r-8f2k1q9z"), "{refused}");
    }

    #[tokio::test]
    async fn a_message_that_was_tried_before_is_not_said_to_be_unsent_when_no_daemon_runs() {
        let dir = tempfile::tempdir().unwrap();
        let socket = dir.path().join("daemon.sock");

        for (reader, why) in [
            (Reader::Me, "No komrade daemon running"),
            (Reader::Agent, "In a sandbox"),
        ] {
            let daemon = ControlPlane::at(at(&socket)).unwrap();
            let radio = Radio { daemon, reader };
            let refused = soon(radio.send(&note(), Tried::Before)).await;
            is_said_to_be_maybe_sent(&refused.unwrap_err(), why);
        }
    }

    /// The mail of the daemon does not run, whatever is asked of it.
    struct Stopped(Publisher<MyMailChange>);

    impl FeatureServer for Stopped {
        type Feature = WalkieTalkie;

        async fn carry_out(&self, _: Actor, _: WalkieTalkieOperation) -> Answered {
            Answered::unavailable()
        }

        fn may_follow(&self, _: &Actor) -> MayFollow {
            MayFollow::Yes
        }

        async fn snapshot(&self) -> SnapshotResult<MyMail> {
            panic!("nobody follows it")
        }

        fn publisher(&self) -> &Publisher<MyMailChange> {
            &self.0
        }

        fn followers_changed(&self, _: usize) {}
    }

    #[tokio::test]
    async fn mail_that_does_not_run_is_said_and_a_peek_marked_nothing() {
        let mut plane = Plane::new(ControlServerConfiguration::default());
        plane.mount(Stopped(Publisher::new())).unwrap();
        let dir = tempfile::tempdir().unwrap();
        let socket = dir.path().join("daemon.sock");
        let listener = tokio::net::UnixListener::bind(&socket).unwrap();
        let _server = ControlServer::start(plane, listener);
        let radio = soon(Radio::tuned(at(&socket), Asks::Me)).await.unwrap();
        let peek = Check {
            then: Then::LeaveUnread,
            ..check()
        };

        let (send, check) = (note(), check());
        let asked = async {
            tokio::join!(
                radio.send(&send, Tried::Never),
                radio.check(&check, Patience::Tries),
                radio.check(&peek, Patience::Tries)
            )
        };
        let (sent, checked, peeked) = soon(asked).await;
        let (checked, peeked) = (checked.unwrap_err(), peeked.unwrap_err());

        let why = "The daemon runs, but its mail does not. Its log says why.";
        is_said_to_be_maybe_sent(&sent.unwrap_err(), why);
        assert_eq!(
            checked.to_string(),
            format!(
                "{why} Messages may count as read: `komrade radio check --request r-0d4f7b12` has them again."
            )
        );
        assert_eq!(
            peeked.to_string(),
            format!("{why} Nothing was marked as read.")
        );
    }

    struct InMemory(MemoryMailStore);

    impl MailStores for InMemory {
        type MailStore = MemoryMailStore;

        fn mail(&self) -> &MemoryMailStore {
            &self.0
        }
    }

    impl WalkieTalkieContext for InMemory {
        type Stores = Self;

        fn stores(&self) -> &Self {
            self
        }

        /// A daemon that stops answers what it was asked first.
        fn waits_within(&self) -> Duration {
            Duration::from_millis(200)
        }
    }

    /// `tom`, and the project `kp` with these workspaces.
    struct Known {
        workspaces: KnownWorkspaces,
        mains: BTreeMap<WorkspaceAddress, SessionId>,
    }

    /// The workspace `kp/api`.
    fn with_the_workspace() -> Known {
        let workspaces = KnownWorkspaces::Read(vec![KnownWorkspace {
            address: "kp/api".parse().unwrap(),
            placed: Placed::NotSaid,
            stands: Stands::Living,
            sessions: [("claude".parse().unwrap(), "a1b2c3d4".into())].into(),
        }]);
        Known {
            workspaces,
            mains: BTreeMap::new(),
        }
    }

    impl Addresses for Known {
        async fn now(&self) -> std::result::Result<AddressBook, AddressesError> {
            Ok(AddressBook {
                me: "tom".parse().unwrap(),
                projects: vec![KnownProject {
                    name: "kp".parse().unwrap(),
                    aliases: BTreeSet::new(),
                    workspaces: self.workspaces.clone(),
                }],
                without_address: BTreeSet::new(),
                not_read: BTreeSet::new(),
                mains: self.mains.clone(),
            })
        }
    }

    /// None of these agents takes its mail by itself.
    impl Agents for Known {
        async fn speaks(&self, _: &SessionId, _: &AgentProcess) -> Speaks {
            Speaks::ForAnother
        }
    }

    /// Every token is that of `claude@kp/api`.
    struct AnyToken;

    impl Proofs for AnyToken {
        async fn prove(&self, _: Token) -> std::result::Result<Actor, NotProven> {
            Ok(Actor::Session {
                id: "a1b2c3d4".into(),
                address: Some("claude@kp/api".parse().unwrap()),
            })
        }
    }

    /// An agent CLI keeps about 30,000 characters of what a command prints, and all of it counts as read.
    #[tokio::test]
    async fn a_check_prints_no_more_than_an_agent_keeps_whatever_was_written() {
        let dir = tempfile::tempdir().unwrap();
        let socket = dir.path().join("daemon.sock");
        let _daemon = mail_at(&socket, &MemoryMailStore::new());
        let (agent, radio) = both_at(&socket);
        let agent = agent.daemon;
        let bodies = ["\n", "\t", "\"\\", "👩", "a\n"];
        for (number, body) in (0..15).zip(bodies.iter().cycle()) {
            // Each answer is another one.
            let options = (0..8).map(|answer| Choice {
                answer: text(&format!("{answer}{}", "\"".repeat(79))),
                leads_to: Some(text(&"\"".repeat(200))),
            });
            let ask = Ask {
                request: format!("request-{number}"),
                question: text(&"\"".repeat(200)),
                body: MailText::new(body.repeat(10_000)),
                options: options.collect(),
                advice: Some(Advice::Recommends {
                    answer: 8,
                    why: text(&"\"".repeat(300)),
                }),
                undoing: Some(Undoing::CanBeUndone),
                holds_up: Some(text(&"\"".repeat(200))),
                ..question()
            };
            let sent = soon(agent.walkie_talkie().ask(&ask)).await.unwrap();
            assert!(sent.is_ok(), "{sent:?}");
        }

        let mut left = usize::MAX;
        for number in 0.. {
            let check = Check {
                request: format!("check-of-{number}"),
                ..check()
            };
            let checked = soon(radio.check(&check, Patience::Tries)).await.unwrap();
            if checked.messages.is_empty() {
                break;
            }
            assert!(checked.left < left, "some of it is handed over each time");
            left = checked.left;
            let text = checked_text(&checked, &check, Reader::Agent, LineWidth::Any);
            let json = serde_json::to_string_pretty(&checked).unwrap();
            for printed in [text, json] {
                let characters = printed.encode_utf16().count();
                assert!(characters < 25_000, "{characters} characters");
            }
        }
        assert_eq!(left, 0);
    }

    /// A daemon with nothing but the mail of `store`.
    pub(super) fn mail_at(socket: &Path, store: &MemoryMailStore) -> ControlServer {
        mail_among(socket, store, with_the_workspace())
    }

    fn mail_among(socket: &Path, store: &MemoryMailStore, known: Known) -> ControlServer {
        let (mail, _events) = WalkieTalkieServer::start(
            InMemory(store.clone()),
            known,
            komrade_kernel::MailMark::new("7f3a9c").unwrap(),
            RunId::from_random_bits(1),
        );
        let mut plane = Plane::new(ControlServerConfiguration::default());
        plane.mount(mail.clone()).unwrap();
        plane.mount_subject(mail).unwrap();
        plane.prove_with(AnyToken);
        let listener = tokio::net::UnixListener::bind(socket).unwrap();
        ControlServer::start(plane, listener)
    }

    /// The radio of `claude@kp/api`, and mine.
    pub(super) fn both_at(socket: &Path) -> (Radio, Radio) {
        let token = Token::new("of-an-agent").unwrap();
        let agent = Radio {
            daemon: ControlPlane::showing(at(socket), token).unwrap(),
            reader: Reader::Agent,
        };
        let mine = Radio {
            daemon: ControlPlane::at(at(socket)).unwrap(),
            reader: Reader::Me,
        };
        (agent, mine)
    }

    fn question() -> Ask {
        Ask {
            request: "r-8f2k1q9z".to_owned(),
            to: Some("tom".to_owned()),
            instead_of: None,
            question: text("Which base?"),
            body: MailText::default(),
            r#in: None,
            options: vec![],
            advice: None,
            undoing: None,
            holds_up: None,
            as_it_is: None,
        }
    }

    #[tokio::test]
    async fn the_answer_to_a_question_is_waited_for_over_a_restart_of_the_daemon() {
        let dir = tempfile::tempdir().unwrap();
        let socket = dir.path().join("daemon.sock");
        let store = MemoryMailStore::new();
        let daemon = mail_at(&socket, &store);
        let (agent, mine) = both_at(&socket);
        let asked = soon(agent.ask(&question(), Tried::Never)).await.unwrap();
        let check = Check {
            answer_to: Some(asked.id.clone()),
            ..check()
        };
        let until = Until::ItIsThere;

        let restarts = async {
            daemon.stop().await;
            std::fs::remove_file(&socket).unwrap();
            // Long enough for whoever waits to be refused by nobody at all.
            tokio::time::sleep(BETWEEN_TRIES / 2).await;
            let daemon = mail_at(&socket, &store);
            let reply = Reply {
                request: "r-55e0aa21".to_owned(),
                message: MessageReference::Id(asked.id.clone()),
                body: text("On main."),
            };
            mine.reply(&reply, Tried::Never).await.unwrap();
            daemon
        };
        let waits = agent.check_until(&check, Patience::Restart(until), until, &|_| ());
        let (answer, _daemon) = soon(async { tokio::join!(waits, restarts) }).await;

        let answer = answer.unwrap();
        assert_eq!(heard(&answer), Heard::Done);
        assert_eq!(answer.messages.len(), 1);
        assert_eq!(answer.messages[0].body, text("On main."));
        let again = soon(agent.check(&check, Patience::Tries)).await.unwrap();
        assert_eq!(again.messages, answer.messages);
    }

    #[tokio::test]
    async fn a_wait_ends_with_its_time_and_says_that_the_question_stays_open() {
        let dir = tempfile::tempdir().unwrap();
        let socket = dir.path().join("daemon.sock");
        let _daemon = mail_at(&socket, &MemoryMailStore::new());
        let (agent, mine) = both_at(&socket);
        let asked = soon(agent.ask(&question(), Tried::Never)).await.unwrap();
        let note = Send {
            to: "claude@kp/api".to_owned(),
            ..note()
        };
        soon(mine.send(&note, Tried::Never)).await.unwrap();
        let check = Check {
            answer_to: Some(asked.id),
            ..check()
        };
        let timeout = Duration::from_millis(100);

        let until = Until::after(Some(timeout));
        let waited = soon(agent.check_until(&check, Patience::Tries, until, &|_| ())).await;

        let waited = waited.unwrap();
        assert_eq!(heard(&waited), Heard::NothingInTime);
        let timeout = Some(Duration::from_secs(90));
        let said = answer_text(&waited, &check, timeout, Reader::Agent, LineWidth::Any);
        assert_eq!(
            said,
            "No answer after 1m 30s. The question stays open, and the answer comes with `komrade radio check`.\n\
             1 more unread: the next `komrade radio check` has them."
        );
    }

    #[tokio::test]
    async fn a_wait_for_a_daemon_that_does_not_come_back_ends_and_is_no_silence() {
        let dir = tempfile::tempdir().unwrap();
        let (agent, _) = both_at(&dir.path().join("daemon.sock"));

        let check = check();
        let at_once = agent.check_until(&check, Patience::Tries, Until::ItIsThere, &|_| ());
        let at_once = soon(at_once).await.unwrap_err();
        let until = Until::after(Some(Duration::from_millis(10)));
        let later = agent.check_until(&check, Patience::Restart(until), until, &|_| ());
        let later = soon(later).await.unwrap_err();

        for said in [at_once, later] {
            assert!(said.to_string().contains("In a sandbox"), "{said}");
        }
    }

    #[tokio::test]
    async fn whoever_waits_is_told_once_that_the_mail_of_their_workspace_is_not_known() {
        let as_the_main_session = [("kp/api".parse().unwrap(), "a1b2c3d4".into())];
        for mains in [as_the_main_session.into(), BTreeMap::new()] {
            let dir = tempfile::tempdir().unwrap();
            let socket = dir.path().join("daemon.sock");
            let known = Known {
                workspaces: KnownWorkspaces::NotRead {
                    reason: "the disk is away".to_owned(),
                },
                mains,
            };
            let _daemon = mail_among(&socket, &MemoryMailStore::new(), known);
            let (agent, _) = both_at(&socket);
            let said = RefCell::new(Vec::new());
            let say = |what: &str| said.borrow_mut().push(what.to_owned());
            // Longer than the daemon lets one wait take, so it is asked more than once.
            let until = Until::after(Some(Duration::from_millis(500)));

            let check = check();
            let waited = soon(agent.check_until(&check, Patience::Tries, until, &say)).await;

            assert_eq!(heard(&waited.unwrap()), Heard::NothingInTime);
            let said = said.into_inner();
            assert_eq!(said.len(), 1, "{said:?}");
            assert!(said[0].contains("the disk is away"), "{said:?}");
        }
    }

    #[tokio::test]
    async fn mail_that_cannot_be_read_now_is_asked_for_again_and_is_never_said_to_be_missing() {
        let dir = tempfile::tempdir().unwrap();
        let socket = dir.path().join("daemon.sock");
        let store = MemoryMailStore::new();
        let _daemon = mail_at(&socket, &store);
        let (agent, mine) = both_at(&socket);
        let note = Send {
            to: "claude@kp/api".to_owned(),
            ..note()
        };
        soon(mine.send(&note, Tried::Never)).await.unwrap();
        store.fail_mailboxes();

        let check = check();
        let refused = soon(agent.check(&check, Patience::Tries)).await;
        let until = Until::after(Some(Duration::from_millis(10)));
        let in_vain = agent.check_until(&check, Patience::Tries, until, &|_| ());
        let in_vain = soon(in_vain).await;
        let said = RefCell::new(Vec::new());
        let say = |what: &str| {
            said.borrow_mut().push(what.to_owned());
            store.read_mailboxes();
        };
        let waits = agent.check_until(&check, Patience::Tries, Until::ItIsThere, &say);
        let came = soon(waits).await.unwrap();

        for refused in [refused, in_vain] {
            let refused = refused.unwrap_err().to_string();
            assert!(
                refused.starts_with("It is not known whether mail came: "),
                "{refused}"
            );
        }
        assert_eq!(came.messages.len(), 1);
        let said = said.into_inner();
        assert_eq!(said.len(), 1, "{said:?}");
        assert!(said[0].contains("the disk is gone"), "{said:?}");
    }

    #[test]
    fn a_time_to_wait_is_given_with_a_wait_alone() {
        #[derive(clap::Parser)]
        struct Waiting {
            #[command(flatten)]
            waits: WaitArgs,
        }
        let read = |line: &str| {
            let words = ["radio"].into_iter().chain(line.split_whitespace());
            <Waiting as clap::Parser>::try_parse_from(words).map(|it| it.waits)
        };

        let waits = read("--wait --timeout 90s").ok().unwrap();
        assert_eq!(waits.timeout, Some(Duration::from_secs(90)));
        assert!(read("--wait").ok().unwrap().timeout.is_none());
        assert!(read("--timeout 90s").is_err());
        assert!(read("--wait --timeout soon").is_err());
        assert!(!Until::after(Some(Duration::MAX)).is_over());
    }

    #[tokio::test]
    async fn the_mail_of_a_check_comes_as_the_daemon_hands_it_over() {
        let served = daemon(Mail {
            checked: Ok(checked(vec![message()])),
            listed: Err(ListError::NotYours {
                address: "tom".parse().unwrap(),
            }),
            ..Mail::default()
        });
        let radio = tuned(&served, as_session()).await;

        let came = soon(radio.check(&check(), Patience::Tries)).await.unwrap();
        let refused = soon(radio.list(&RadioListArgs {
            address: Some("tom".to_owned()),
            unread: true,
            waits_for_me: false,
            radio: RadioArgs {
                output: TextOrJson::Text,
                daemon: SocketArgs::default(),
            },
        }))
        .await;

        assert_eq!(came, checked(vec![message()]));
        let refused = refused.unwrap_err().to_string();
        assert!(refused.contains("for the user alone"), "{refused}");
        let list = served.asked().pop().unwrap();
        assert!(list.contains(r#""only":["unread"]"#), "{list}");
    }

    #[tokio::test]
    async fn a_daemon_that_does_not_run_or_is_older_sent_nothing() {
        let dir = tempfile::tempdir().unwrap();
        let socket = dir.path().join("daemon.sock");
        let radio = |reader| Radio {
            daemon: ControlPlane::at(at(&socket)).unwrap(),
            reader,
        };

        let mine = soon(radio(Reader::Me).send(&note(), Tried::Never)).await;
        let of_agent = soon(radio(Reader::Agent).send(&note(), Tried::Never)).await;
        let checked = soon(radio(Reader::Agent).check(&check(), Patience::Tries)).await;
        let _server = OlderDaemon::default().listen(&socket);
        let older = soon(radio(Reader::Me).send(&note(), Tried::Never)).await;

        assert_eq!(
            mine.unwrap_err().to_string(),
            "Nothing was sent: the daemon does not run."
        );
        for said in [of_agent.unwrap_err(), checked.unwrap_err()] {
            assert!(said.to_string().contains("In a sandbox"), "{said}");
        }
        let older = older.unwrap_err().to_string();
        assert!(older.starts_with("The daemon is older"), "{older}");
    }

    #[test]
    fn a_body_is_the_words_or_a_file() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("body.md");
        std::fs::write(&file, "From a file").unwrap();

        assert_eq!(body(None, None).unwrap(), "");
        assert_eq!(body(Some("Words".to_owned()), None).unwrap(), "Words");
        assert_eq!(body(None, Some(file)).unwrap(), "From a file");
        let missing = body(None, Some(dir.path().join("none"))).unwrap_err();
        assert!(missing.to_string().starts_with("Nothing was sent"));
    }
}
