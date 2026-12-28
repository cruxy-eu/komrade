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
use komrade_control_client::{ControlClient, LiveStream, SendError as Unsent, StreamError};

pub use komrade_walkie_talkie_api::{
    Address, Check, CheckError, Checked, Cut, Ended, Field, Kind, ListError, ListSafehouses,
    ListedSafehouse, ListedSafehouses, MailReference, MailReferenceError, MailText, Message,
    MessageId, MyMail, MyMailChange, NotMarked, Only, Reaches, Read, ReadError, ReadSafehouse,
    SafehouseId, Send, SendError, SendKind, Sent, SessionAddress, Then, Timestamp, Waiting,
    WalkieTalkie, WorkspaceAddress, Writer,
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
        self.ask(send).await
    }

    /// Hands over the unread mail of whoever asks. When no answer came, the same [`Check`] has the same messages.
    ///
    /// # Errors
    ///
    /// The outer error when the daemon gave no answer of its own, as [`ControlClient::send`] says.
    pub async fn check(&self, check: &Check) -> Result<Result<Checked, CheckError>, Unsent> {
        self.ask(check).await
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
        self.ask(list).await
    }

    /// Reads one safehouse, and marks nothing.
    ///
    /// # Errors
    ///
    /// The outer error when the daemon gave no answer of its own, as [`ControlClient::send`] says.
    pub async fn read(&self, read: &Read) -> Result<Result<ReadSafehouse, ReadError>, Unsent> {
        self.ask(read).await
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

    async fn ask<O: Operation + Clone>(
        &self,
        operation: &O,
    ) -> Result<Result<O::Answer, O::Error>, Unsent> {
        let answer = self.control.send(operation.clone()).await;
        answer.map_err(|error| (*error).clone())
    }
}
