//! The edge of the fleet inside a daemon.
//!
//! One task owns the fleet's state machine, `komrade_fleet::Fleet`: it hands it one request at a time and carries
//! out what it returns. Before it takes anything, it loads the directory that the store of its context kept.
//! When the store kept none, the daemon starts for the first time: the task asks the context for the projects of
//! the machine's configuration, and the fleet makes the directory of this machine with a factory of each.
//! That happens once: from then on the store has a directory, and the projects are not asked again.
//!
//! It binds the operations of `komrade_fleet_api` to requests, maps the directory to the wire's, and publishes each
//! change of it under the next revision. It saves the directory each time the fleet says so, in the order in which
//! it said so; a save that fails is logged, and the fleet goes on.
//! A store that cannot load leaves the feature unavailable: nothing is answered and no snapshot is given, so a
//! directory that a store cannot read is never replaced by a new one.
//!
//! | Type | Is |
//! |---|---|
//! | [`FleetContext`] | The parts the fleet is handed: its stores, this machine's name, and the projects of a first start. |
//! | [`FleetServer`] | The handle of the task: what the control server mounts. |
//! | [`FleetEvents`] | What the fleet tells without being asked, for the daemon to put on its bus. |
//!
//! # IO
//!
//! This crate is part of the IO edge: it runs a task and its channels on Tokio.
//! The mapping to the wire is sans-IO code.

mod wire;

use std::sync::Arc;

use komrade_control_api::{Revision, RunId, Snapshot};
use komrade_control_server::{FeatureServer, Publisher, Reply, SnapshotError, SnapshotResult};
use komrade_fleet::{
    Answer, DirectoryStore, Fleet, FleetEvent, FleetStores, Input, Output, ProjectFound, RequestId,
};
use komrade_fleet_api::{
    ChangeFactory, DeclareFactory, Directory, DirectoryChange, FleetOperation, RemoveFactory,
};
use komrade_kernel::MachineName;
use tokio::sync::{mpsc, oneshot};

/// The parts the fleet of a daemon is handed.
pub trait FleetContext: Send + Sync + 'static {
    /// The stores of the fleet: the archive of the daemon, of which the fleet sees its own.
    type Stores: FleetStores + 'static;

    fn stores(&self) -> &Self::Stores;

    /// What this machine is called, for the directory of a first start. A kept directory names its machine itself.
    fn this_machine(&self) -> MachineName;

    /// The projects of the machine's configuration, with the clones found in their directories.
    /// Asked once, on the first start, and never again.
    fn projects(&self) -> impl Future<Output = Vec<ProjectFound>> + Send;
}

/// The fleet inside a daemon: the handle of the task that owns it. A clone reaches the same task.
#[derive(Clone)]
pub struct FleetServer {
    messages: mpsc::UnboundedSender<Message>,
    publisher: Arc<Publisher<DirectoryChange>>,
}

/// What the fleet tells without being asked, in the order in which it happened.
///
/// The daemon takes every event and puts it on its bus; events that nobody takes wait here.
pub struct FleetEvents {
    events: mpsc::UnboundedReceiver<FleetEvent>,
}

impl FleetEvents {
    /// The next event. Waits until there is one, and is `None` once the fleet is gone.
    pub async fn next(&mut self) -> Option<FleetEvent> {
        self.events.recv().await
    }
}

/// What the task of the fleet takes, one at a time.
enum Message {
    Operation(FleetOperation, oneshot::Sender<Reply>),
    Snapshot(oneshot::Sender<Snapshot<Directory>>),
}

impl FleetServer {
    /// Starts the task that owns the fleet over `context`, on the runtime that the caller runs on.
    ///
    /// The snapshots of its live state name `run`, the run of the daemon.
    /// Its events come out of the [`FleetEvents`] it returns.
    pub fn start<C: FleetContext>(context: C, run: RunId) -> (Self, FleetEvents) {
        let (messages, inbox) = mpsc::unbounded_channel();
        let (emitted, events) = mpsc::unbounded_channel();
        let publisher = Arc::new(Publisher::new());
        tokio::spawn(run_fleet(
            context,
            inbox,
            Task {
                emitted,
                publisher: Arc::clone(&publisher),
                run,
                revision: Revision::INITIAL,
                next_request: 0,
            },
        ));
        (
            Self {
                messages,
                publisher,
            },
            FleetEvents { events },
        )
    }
}

impl FeatureServer for FleetServer {
    type Feature = komrade_fleet_api::Fleet;

    async fn carry_out(&self, operation: FleetOperation) -> Reply {
        let (answer, answered) = oneshot::channel();
        if self
            .messages
            .send(Message::Operation(operation, answer))
            .is_err()
        {
            return Reply::unavailable();
        }
        answered.await.unwrap_or_else(|_| Reply::unavailable())
    }

    async fn snapshot(&self) -> SnapshotResult<Directory> {
        let (answer, answered) = oneshot::channel();
        if self.messages.send(Message::Snapshot(answer)).is_err() {
            return Err(SnapshotError::Unavailable.into());
        }
        answered
            .await
            .map_err(|_| SnapshotError::Unavailable.into())
    }

    fn publisher(&self) -> &Publisher<DirectoryChange> {
        &self.publisher
    }

    fn followers_changed(&self, _: usize) {}
}

/// What the task holds besides the fleet.
struct Task {
    emitted: mpsc::UnboundedSender<FleetEvent>,
    publisher: Arc<Publisher<DirectoryChange>>,
    run: RunId,
    /// The revision of the last change published.
    revision: Revision,
    next_request: u64,
}

/// Loads the fleet, then takes one message at a time until every handle is gone.
async fn run_fleet<C: FleetContext>(
    context: C,
    mut inbox: mpsc::UnboundedReceiver<Message>,
    mut task: Task,
) {
    let store = context.stores().directory();
    let mut fleet = match store.load().await {
        Ok(Some(directory)) => Fleet::kept(directory),
        Ok(None) => {
            let projects = context.projects().await;
            let (fleet, outputs) = Fleet::founded(context.this_machine(), &projects);
            tracing::info!(
                machine = %fleet.directory().this_machine(),
                factories = fleet.directory().factories().count(),
                "the fleet directory is made, with a factory of each project of the configuration"
            );
            // When this first save fails, the store still keeps no directory, so the next start makes it again from
            // the projects: the conversion is done once it is kept.
            task.carry_out(store, outputs).await;
            fleet
        }
        Err(error) => {
            tracing::error!(%error, "the fleet directory cannot be loaded, so the fleet is unavailable");
            // The inbox goes with the task, so every operation and every snapshot is told that nothing answers.
            return;
        }
    };
    while let Some(message) = inbox.recv().await {
        match message {
            Message::Operation(operation, reply) => {
                task.next_request += 1;
                let id = RequestId::new(task.next_request);
                let outputs = fleet.handle(Input::Asked {
                    id,
                    request: wire::request(operation),
                });
                if let Some(answered) = task.carry_out(store, outputs).await {
                    let _ = reply.send(answered);
                }
            }
            Message::Snapshot(answer) => {
                let _ = answer.send(Snapshot {
                    run: task.run,
                    revision: task.revision,
                    state: wire::directory(fleet.directory()),
                });
            }
        }
    }
}

impl Task {
    /// Carries out `outputs` in their order, and returns the reply to the request they answer, when they answer one.
    async fn carry_out(
        &mut self,
        store: &impl DirectoryStore,
        outputs: Vec<Output>,
    ) -> Option<Reply> {
        let mut reply = None;
        for output in outputs {
            match output {
                Output::Save { directory } => {
                    if let Err(error) = store.save(&directory).await {
                        tracing::error!(%error, "the fleet directory was not kept");
                    }
                }
                Output::Emit(event) => {
                    self.revision = self.revision.next();
                    self.publisher.publish(self.revision, wire::change(&event));
                    // Nobody may take the events: the fleet goes on.
                    let _ = self.emitted.send(event);
                }
                Output::Answer { answer, .. } => reply = Some(answered(answer)),
                Output::LeftOut(left_out) => {
                    tracing::warn!(
                        %left_out,
                        remedy = left_out.remedy(),
                        "a project of the configuration did not become a factory, and is not read again"
                    );
                }
            }
        }
        reply
    }
}

/// The reply that an answer of the fleet is, in the words of its operation.
fn answered(answer: Answer) -> Reply {
    match answer {
        Answer::FactoryDeclared(declared) => Reply::of::<DeclareFactory>(
            declared
                .map(|factory| wire::factory(&factory))
                .map_err(wire::declare_error),
        ),
        Answer::FactoryChanged(changed) => Reply::of::<ChangeFactory>(
            changed
                .map(|factory| wire::factory(&factory))
                .map_err(wire::change_error),
        ),
        Answer::FactoryRemoved(removed) => Reply::of::<RemoveFactory>(
            removed
                .map(|factory| wire::factory(&factory))
                .map_err(wire::remove_error),
        ),
    }
}
