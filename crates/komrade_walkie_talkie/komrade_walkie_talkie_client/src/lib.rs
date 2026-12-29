//! A typed client of the Walkie Talkie on the control plane: one method for each operation, and my own mailbox, as it is
//! now or as it changes.
//!
//! Whose mail it sends and reads is whoever its [`ControlClient`] asks as: the session whose token it shows, or else me.
//! It re-exports the types of `komrade_walkie_talkie_api` that its methods name, so its callers depend on it alone.
//!
//! # IO
//!
//! It does none of its own: it calls `komrade_control_client`.

use komrade_control_api::Operation;
use komrade_control_client::{
    ControlClient, LiveStream, SendError as Unsent, StreamError, SubjectStream, SubjectStreamError,
};

pub use komrade_walkie_talkie_api::{
    Address, Advice, AgentProcess, Ask, Asks, Check, CheckError, Checked, Choice, Cut, Delivery,
    DeliveryError, DeliveryPrinted, Ended, Field, HandedMail, KeptMessage, Kind, Lacking,
    LastMessage, ListError, ListMessages, ListSafehouses, ListedMessages, ListedSafehouse,
    ListedSafehouses, MailReference, MailReferenceError, MailText, Mark, MarkAs, MarkError,
    Message, MessageId, MessageReference, MessageReferenceError, Messages, MessagesError,
    MessagesOf, Moment, MyMail, MyMailChange, Newest, NewestChange, NotMarked, Only, Opener,
    Reaches, Read, ReadError, ReadSafehouse, Reply, Rest, SafehouseId, Scope, Send, SendError,
    SendKind, Sent, SessionAddress, SessionId, Since, TakeBack, TakeDelivery, Takes, Then,
    Timestamp, ToMark, Turn, Undoing, Unread, UnreadMessage, WaitForMail, Waited, Waiting,
    WaitsForMain, WalkieTalkie, WentOn, WentOnWithoutMe, WorkspaceAddress, WorkspaceNotKnown,
    Writer,
};

/// A client of the mail, over a client of the control plane. A clone shares its connections.
#[derive(Debug, Clone)]
pub struct WalkieTalkieClient {
    control: ControlClient,
}

impl WalkieTalkieClient {
    pub fn new(control: ControlClient) -> Self {
        Self { control }
    }

    /// Sends a message. When no answer came, the same [`Send`] can be asked again, and sends it once.
    ///
    /// # Errors
    ///
    /// The outer error when the daemon gave no answer of its own, as [`ControlClient::send`] says.
    pub async fn send(&self, send: &Send) -> Result<Result<Sent, SendError>, Unsent> {
        self.carry_out(send).await
    }

    /// Sends a question of a session, and does not wait for the answer. When no answer of the daemon came, the same [`Ask`]
    /// can be asked again, and sends it once.
    ///
    /// # Errors
    ///
    /// The outer error when the daemon gave no answer of its own, as [`ControlClient::send`] says.
    pub async fn ask(&self, ask: &Ask) -> Result<Result<Sent, SendError>, Unsent> {
        self.carry_out(ask).await
    }

    /// Takes a question of whoever asks back. When no answer came, the same [`TakeBack`] can be asked again, and sends it
    /// once.
    ///
    /// # Errors
    ///
    /// The outer error when the daemon gave no answer of its own, as [`ControlClient::send`] says.
    pub async fn take_back(&self, take: &TakeBack) -> Result<Result<Sent, SendError>, Unsent> {
        self.carry_out(take).await
    }

    /// Says that whoever asks went on without the answer to a question of theirs. When no answer came, the same [`WentOn`]
    /// can be asked again, and sends it once.
    ///
    /// # Errors
    ///
    /// The outer error when the daemon gave no answer of its own, as [`ControlClient::send`] says.
    pub async fn went_on(&self, went_on: &WentOn) -> Result<Result<Sent, SendError>, Unsent> {
        self.carry_out(went_on).await
    }

    /// Replies to a message. When no answer came, the same [`Reply`] can be asked again, and sends it once.
    ///
    /// # Errors
    ///
    /// The outer error when the daemon gave no answer of its own, as [`ControlClient::send`] says.
    pub async fn reply(&self, reply: &Reply) -> Result<Result<Sent, SendError>, Unsent> {
        self.carry_out(reply).await
    }

    /// Hands over the unread mail of whoever asks. When no answer came, the same [`Check`] has the same messages.
    ///
    /// # Errors
    ///
    /// The outer error when the daemon gave no answer of its own, as [`ControlClient::send`] says.
    pub async fn check(&self, check: &Check) -> Result<Result<Checked, CheckError>, Unsent> {
        self.carry_out(check).await
    }

    /// Waits until there is mail for whoever asks, for some 20 seconds, and marks nothing. Who gives up took none.
    ///
    /// # Errors
    ///
    /// The outer error when the daemon gave no answer of its own, as [`ControlClient::send`] says.
    pub async fn wait_for_mail(
        &self,
        wait: &WaitForMail,
    ) -> Result<Result<Waited, CheckError>, Unsent> {
        self.carry_out(wait).await
    }

    /// Hands the agent of a session its mail as it works. It is for its hooks.
    ///
    /// # Errors
    ///
    /// The outer error when the daemon gave no answer of its own, as [`ControlClient::send`] says.
    pub async fn take_delivery(
        &self,
        take: &TakeDelivery,
    ) -> Result<Result<Delivery, DeliveryError>, Unsent> {
        self.carry_out(take).await
    }

    /// Says that a delivery was printed for its agent. Without it, its messages come again.
    ///
    /// # Errors
    ///
    /// The outer error when the daemon gave no answer of its own, as [`ControlClient::send`] says.
    pub async fn delivery_printed(
        &self,
        printed: &DeliveryPrinted,
    ) -> Result<Result<(), DeliveryError>, Unsent> {
        self.carry_out(printed).await
    }

    /// Lists safehouses, and marks nothing.
    ///
    /// # Errors
    ///
    /// The outer error when the daemon gave no answer of its own, as [`ControlClient::send`] says.
    pub async fn safehouses(
        &self,
        list: &ListSafehouses,
    ) -> Result<Result<ListedSafehouses, ListError>, Unsent> {
        self.carry_out(list).await
    }

    /// Reads one safehouse, and marks nothing.
    ///
    /// # Errors
    ///
    /// The outer error when the daemon gave no answer of its own, as [`ControlClient::send`] says.
    pub async fn read(&self, read: &Read) -> Result<Result<ReadSafehouse, ReadError>, Unsent> {
        self.carry_out(read).await
    }

    /// Reads messages of others too, one after the other, and marks nothing. It is refused to a session.
    ///
    /// # Errors
    ///
    /// The outer error when the daemon gave no answer of its own, as [`ControlClient::send`] says.
    pub async fn messages(
        &self,
        list: &ListMessages,
    ) -> Result<Result<ListedMessages, MessagesError>, Unsent> {
        self.carry_out(list).await
    }

    /// Marks what I was shown of a safehouse as read. It can be asked again whatever came of it. It is refused to a session.
    ///
    /// # Errors
    ///
    /// The outer error when the daemon gave no answer of its own, as [`ControlClient::send`] says.
    pub async fn mark(&self, mark: &Mark) -> Result<Result<(), MarkError>, Unsent> {
        self.carry_out(mark).await
    }

    /// Follows where the newest message of `scope` is. It is refused to a session.
    ///
    /// # Errors
    ///
    /// As [`ControlClient::follow_subject`] says.
    pub async fn follow_messages(
        &self,
        scope: &Scope,
    ) -> Result<SubjectStream<Messages>, SubjectStreamError> {
        let stream = self.control.follow_subject(scope).await;
        stream.map_err(|error| (*error).clone())
    }

    /// Follows my mailbox: the whole of it first, then what changes in it. It is refused to a session.
    ///
    /// # Errors
    ///
    /// As [`ControlClient::follow`] says.
    pub async fn follow(&self) -> Result<LiveStream<WalkieTalkie>, StreamError> {
        let stream = self.control.follow().await;
        stream.map_err(|error| (*error).clone())
    }

    /// My mailbox as it is now. It is refused to a session.
    ///
    /// # Errors
    ///
    /// As [`ControlClient::snapshot`] says.
    pub async fn my_mail(&self) -> Result<MyMail, StreamError> {
        let mine = self.control.snapshot::<WalkieTalkie>().await;
        mine.map_err(|error| (*error).clone())
    }

    async fn carry_out<O: Operation + Clone>(
        &self,
        operation: &O,
    ) -> Result<Result<O::Answer, O::Error>, Unsent> {
        let answer = self.control.send(operation.clone()).await;
        answer.map_err(|error| (*error).clone())
    }
}
