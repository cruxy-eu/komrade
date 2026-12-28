//! The terminal of a session on the control plane: an attach for each follower, in the two halves of its stream.

use std::sync::Arc;

use komrade_control_api::ByteSubject;
use komrade_control_server::{
    AttachError, Attached, ByteInput, ByteOutput, ByteSubjectServer, Output,
};
use komrade_sessions_api::{
    SessionTerminal, SessionTerminalName, Sizing, TerminalEnd, TerminalSize, TerminalView,
};

use crate::{SessionsContext, SessionsServer, Ticks};

/// A terminal that a [`SessionsContext`] attached one follower to.
///
/// Every method takes `&self`: what I type goes in while what comes next is waited for. Each is awaited by one at a time.
/// Dropping it detaches, and never ends the terminal. Its future may be dropped right before it.
pub trait AttachedTerminal: Send + Sync + 'static {
    /// What the terminal draws next, or why nothing does any more. It is asked again once the follower took what came
    /// before.
    fn next(&self) -> impl Future<Output = Output<TerminalEnd>> + Send;

    /// Types `bytes`, and waits while the terminal does not take them. One that ended drops them.
    fn type_bytes(&self, bytes: Vec<u8>) -> impl Future<Output = ()> + Send;

    /// Draws at another size from now on.
    fn resize(&self, size: TerminalSize) -> impl Future<Output = ()> + Send;

    /// Changes whether the size of the follower counts. Saying [`Sizing::Fits`] again takes the size back from another
    /// client that was used since.
    fn set_sizing(&self, sizing: Sizing) -> impl Future<Output = ()> + Send;
}

/// The half that draws. The terminal is let go of with the second half.
pub struct TerminalOutput<A>(Arc<A>);

/// The half that types.
pub struct TerminalInput<A> {
    terminal: Arc<A>,
    /// What the terminal was last told.
    view: TerminalView,
}

impl<A: AttachedTerminal> ByteOutput for TerminalOutput<A> {
    type End = TerminalEnd;

    async fn next(&mut self) -> Output<TerminalEnd> {
        self.0.next().await
    }
}

impl<A: AttachedTerminal> ByteInput for TerminalInput<A> {
    type View = TerminalView;

    async fn write(&mut self, bytes: &[u8]) {
        self.terminal.type_bytes(bytes.to_vec()).await;
    }

    /// Tells the terminal what is news, or that it counts once more when nothing is. A new size needs no word on whether
    /// it counts: with it a follower that the terminal fits takes the size back from another client by itself.
    async fn change_view(&mut self, view: TerminalView) {
        let before = std::mem::replace(&mut self.view, view);
        let resized = view.size != before.size;
        let weighed = view.sizing != before.sizing || !resized;
        // One that gives way does so before it has another size, so that its new size never counts.
        if weighed && view.sizing == Sizing::GivesWay {
            self.terminal.set_sizing(view.sizing).await;
        }
        if resized {
            self.terminal.resize(view.size).await;
        }
        if weighed && view.sizing == Sizing::Fits {
            self.terminal.set_sizing(view.sizing).await;
        }
    }
}

impl<C: SessionsContext, T: Ticks> ByteSubjectServer for SessionsServer<C, T> {
    type Subject = SessionTerminal;
    type Output = TerminalOutput<C::Attached>;
    type Input = TerminalInput<C::Attached>;

    async fn attach(
        &self,
        SessionTerminalName { id }: &SessionTerminalName,
        view: TerminalView,
    ) -> Result<
        Attached<Self::Output, Self::Input>,
        AttachError<<SessionTerminal as ByteSubject>::End>,
    > {
        let terminal = Arc::new(self.shared.context.attach(id.clone(), view).await?);
        Ok(Attached {
            output: TerminalOutput(Arc::clone(&terminal)),
            input: TerminalInput { terminal, view },
        })
    }
}
