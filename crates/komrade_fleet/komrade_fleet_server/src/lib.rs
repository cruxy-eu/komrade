//! The edge of the fleet inside a daemon.
//!
//! One task owns the fleet's state machine, `komrade_fleet::Fleet`: it hands it one request at a time and carries
//! out what it returns. Before it takes anything, it loads the directory that the store of its context kept.
//! When the store kept none, the daemon starts for the first time: the fleet makes the directory of this
//! machine, with no factory and no project in it, and the store has a directory from then on.
//!
//! It binds the operations of `komrade_fleet_api` to requests, maps the directory to the wire's, and publishes what
//! is another one in it, each under the next revision. It makes the directory of a project and saves the fleet
//! directory when the fleet says so, and hands back how that went: an operation is answered once its change is kept,
//! and refused when it could not be.
//! Before it removes a project, it asks the [`ProjectWorkspaces`] it is handed what is left in it.
//! It searches the directories of the projects for clones on tasks of their own, as it starts and when a project
//! gets another directory, so nothing waits for a search. What one finds is published as it comes in.
//! A store that cannot load leaves the directory unavailable: nothing about it is answered and no snapshot is given,
//! so a directory that a store cannot read is never replaced by a new one.
//! It pairs this machine with others through the [`Pairing`] of its context, aside from that task, because pairing
//! waits for another machine, and publishes how the machine stands on the mesh with the directory.
//! The health of the daemon is a subject of its own, which does not need the directory.
//! However the task ends, the publisher of the live state closes with it.
//!
//! | Type | Is |
//! |---|---|
//! | [`FleetContext`] | The parts the fleet is handed: its stores, the directories of the projects on disk, the pairing with other machines, the health of the daemon, this machine's name, and where new directories go. |
//! | [`FleetServer`] | The handle of the task: what the control server mounts. |
//! | [`HealthServer`] | The health of the daemon: the subject that the control server mounts next to it. |
//! | [`FleetEvents`] | What the fleet tells without being asked, for the daemon to put on its bus. |
//!
//! # IO
//!
//! This crate is part of the IO edge: it runs a task and its channels on Tokio.
//! The mapping to the wire is sans-IO code.

mod health;
mod host;
mod wire;

pub use health::HealthServer;

use std::collections::{BTreeSet, VecDeque};
use std::sync::Arc;

use komrade_control_api::{Actor, Revision, RunId, Snapshot};
use komrade_control_server::{
    FeatureServer, MayFollow, Publisher, Reply, SnapshotError, SnapshotResult,
};
use komrade_fleet::{
    Answer, DaemonHealth, DirectoryStore, Fleet, FleetDirectory, FleetEvent, FleetStores,
    FoundClone, Input, MeshState, Output, Pairing, ProjectDir, ProjectDirs, ProjectWorkspaces,
    Request, RequestId,
};
use komrade_fleet_api::{
    ChangeFactory, ChangeProject, DeclareFactory, DeclareProject, Directory, DirectoryChange,
    FleetOperation, RemoveFactory, RemoveProject,
};
use komrade_kernel::{KomradeName, MachineName};
use tokio::sync::{mpsc, oneshot};
use tokio::task::JoinSet;

use crate::host::{ContextHost, Host};
use crate::wire::Asked;

/// The parts the fleet of a daemon is handed.
pub trait FleetContext: Send + Sync + 'static {
    /// The stores of the fleet: the archive of the daemon, of which the fleet sees its own.
    type Stores: FleetStores + 'static;

    /// The directories of the projects on this machine.
    type Dirs: ProjectDirs + 'static;

    fn stores(&self) -> &Self::Stores;

    fn dirs(&self) -> &Self::Dirs;

    /// The pairing of this machine with others.
    type Pairing: Pairing + 'static;

    fn pairing(&self) -> &Self::Pairing;

    /// The daemon, as far as it says how it is doing.
    type Health: DaemonHealth + 'static;

    fn health(&self) -> &Self::Health;

    /// Where the directory of a project is made that is declared with none.
    fn workspaces_root(&self) -> ProjectDir;

    /// What this machine is called, for the directory of a first start. A kept directory names its machine itself.
    fn this_machine(&self) -> MachineName;

    /// What I am called, for the directory of a first start. A kept directory has my name itself, and one without it
    /// cannot be read.
    fn me(&self) -> KomradeName;
}

/// The fleet inside a daemon: the handle of the task that owns it. A clone reaches the same task.
#[derive(Clone)]
pub struct FleetServer {
    messages: mpsc::UnboundedSender<Message>,
    publisher: Arc<Publisher<DirectoryChange>>,
    host: Arc<dyn Host>,
    health: HealthServer,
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
    Request(Request, oneshot::Sender<Reply>),
    Snapshot(oneshot::Sender<Snapshot<Directory>>),
    Directory(oneshot::Sender<FleetDirectory>),
    ClonesStated(BTreeSet<FoundClone>),
}

impl FleetServer {
    /// Starts the task that owns the fleet over `context`, on the runtime that the caller runs on.
    ///
    /// The `workspaces` are not in the context, because another feature fills them.
    ///
    /// The snapshots of its live state name `run`, the run of the daemon.
    /// Its events come out of the [`FleetEvents`] it returns.
    pub fn start<C: FleetContext>(
        context: C,
        workspaces: impl ProjectWorkspaces + 'static,
        run: RunId,
    ) -> (Self, FleetEvents) {
        let (messages, inbox) = mpsc::unbounded_channel();
        let (emitted, events) = mpsc::unbounded_channel();
        let publisher = Arc::new(Publisher::new());
        let context = Arc::new(context);
        let host = Arc::new(ContextHost(Arc::clone(&context)));
        let health = HealthServer::start(Arc::clone(&context), run);
        tokio::spawn(run_fleet(
            context,
            workspaces,
            inbox,
            emitted,
            Arc::clone(&publisher),
            run,
        ));
        (
            Self {
                messages,
                publisher,
                host,
                health,
            },
            FleetEvents { events },
        )
    }

    /// The streams of the health of the daemon, for the control server to mount.
    pub fn health(&self) -> HealthServer {
        self.health.clone()
    }

    /// The fleet directory as it is kept, once it was loaded. None when it could not be: the fleet is unavailable.
    pub async fn directory(&self) -> Option<FleetDirectory> {
        let (answer, answered) = oneshot::channel();
        self.messages.send(Message::Directory(answer)).ok()?;
        answered.await.ok()
    }

    /// Tells the fleet every clone and worktree that is known on this machine now, in place of those told before.
    pub fn clones_stated(&self, clones: BTreeSet<FoundClone>) {
        // A fleet that could not be loaded is unavailable, and hears nothing.
        let _ = self.messages.send(Message::ClonesStated(clones));
    }
}

impl FeatureServer for FleetServer {
    type Feature = komrade_fleet_api::Fleet;

    async fn carry_out(&self, _: Actor, operation: FleetOperation) -> Reply {
        let request = match wire::asked(operation) {
            Ok(Asked::Directory(request)) => request,
            Ok(Asked::Host(request)) => return self.host.carry_out(request).await,
            Err(refused) => return refused,
        };
        let (answer, answered) = oneshot::channel();
        if self
            .messages
            .send(Message::Request(request, answer))
            .is_err()
        {
            return Reply::unavailable();
        }
        answered.await.unwrap_or_else(|_| Reply::unavailable())
    }

    /// Pairing and the polling need no directory. What does is answered as unavailable, because its task is gone.
    async fn carry_out_closed(&self, actor: Actor, operation: FleetOperation) -> Reply {
        self.carry_out(actor, operation).await
    }

    fn may_follow(&self, _: &Actor) -> MayFollow {
        MayFollow::Yes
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

/// What the task holds.
struct Task<C, W> {
    context: Arc<C>,
    workspaces: W,
    fleet: Fleet,
    mesh: MeshState,
    searches: JoinSet<(ProjectDir, BTreeSet<FoundClone>)>,
    emitted: mpsc::UnboundedSender<FleetEvent>,
    publisher: Arc<Publisher<DirectoryChange>>,
    run: RunId,
    /// The live state as it was last published.
    published: Directory,
    /// The revision of the last change published.
    revision: Revision,
    next_request: u64,
}

/// Loads the fleet, then takes one message, the end of one search or another state on the mesh at a time, until every
/// handle is gone.
async fn run_fleet<C: FleetContext, W: ProjectWorkspaces>(
    context: Arc<C>,
    workspaces: W,
    mut inbox: mpsc::UnboundedReceiver<Message>,
    emitted: mpsc::UnboundedSender<FleetEvent>,
    publisher: Arc<Publisher<DirectoryChange>>,
    run: RunId,
) {
    let _closing = publisher.close_on_drop();
    let (fleet, outputs) = match context.stores().directory().load().await {
        Ok(Some(directory)) => Fleet::kept(directory, context.workspaces_root()),
        Ok(None) => {
            let (fleet, outputs) = Fleet::founded(
                context.this_machine(),
                context.me(),
                context.workspaces_root(),
            );
            tracing::info!(
                machine = %fleet.directory().this_machine(),
                "the fleet directory is made, with no factory in it"
            );
            (fleet, outputs)
        }
        Err(error) => {
            tracing::error!(%error, "the fleet directory cannot be loaded, so the fleet is unavailable");
            // The inbox goes with the task, so every operation and every snapshot is told that nothing answers.
            return;
        }
    };
    let mesh = context.pairing().state().await;
    let mut task = Task {
        context: Arc::clone(&context),
        workspaces,
        published: wire::directory(&fleet, &mesh),
        fleet,
        mesh,
        searches: JoinSet::new(),
        emitted,
        publisher,
        run,
        revision: Revision::INITIAL,
        next_request: 0,
    };
    // When the first save of a new directory fails, the store still keeps none, so the next start makes it again.
    task.carry_out(outputs).await;
    loop {
        let message = tokio::select! {
            message = inbox.recv() => message,
            mesh = context.pairing().state_after(&task.mesh) => {
                task.mesh = mesh;
                task.publish();
                continue;
            }
            Some(searched) = task.searches.join_next() => {
                match searched {
                    Ok((directory, clones)) => {
                        task.take(Input::Searched { directory, clones }).await;
                    }
                    Err(error) => {
                        tracing::error!(%error, "a search of the directory of a project broke off");
                    }
                }
                continue;
            }
        };
        match message {
            Some(Message::Request(request, reply)) => {
                let _ = reply.send(task.ask(request).await);
            }
            Some(Message::Snapshot(answer)) => {
                let _ = answer.send(Snapshot {
                    run: task.run,
                    revision: task.revision,
                    state: task.published.clone(),
                });
            }
            Some(Message::Directory(answer)) => {
                let _ = answer.send(task.fleet.directory().clone());
            }
            Some(Message::ClonesStated(clones)) => {
                task.take(Input::ClonesStated { clones }).await;
            }
            None => return,
        }
    }
}

impl<C: FleetContext, W: ProjectWorkspaces> Task<C, W> {
    /// Carries out `request` to its end, and returns the reply to it.
    async fn ask(&mut self, request: Request) -> Reply {
        self.next_request += 1;
        let id = RequestId::new(self.next_request);
        self.take(Input::Asked { id, request })
            .await
            .unwrap_or_else(Reply::unavailable)
    }

    /// Hands `input` to the fleet, and carries out what follows.
    async fn take(&mut self, input: Input) -> Option<Reply> {
        let outputs = self.fleet.handle(input);
        self.carry_out(outputs).await
    }

    /// Carries out `outputs` in their order and hands their results to the fleet, until nothing follows any more.
    /// Publishes what is another one in the live state, and returns the reply to the request that was answered,
    /// when one was.
    async fn carry_out(&mut self, outputs: Vec<Output>) -> Option<Reply> {
        let mut reply = None;
        let mut outputs = VecDeque::from(outputs);
        while let Some(output) = outputs.pop_front() {
            match output {
                Output::MakeDirectory { id, directory } => {
                    let made = self.context.dirs().make(&directory).await;
                    outputs.extend(self.fleet.handle(Input::DirectoryMade { id, made }));
                }
                Output::AskWorkspaces { id, project } => {
                    let left = self.workspaces.left_in(&project).await;
                    outputs.extend(self.fleet.handle(Input::WorkspacesTold { id, left }));
                }
                Output::Save { id, directory } => {
                    let saved = self.context.stores().directory().save(&directory).await;
                    if let Err(error) = &saved {
                        tracing::error!(%error, "the fleet directory was not kept");
                    }
                    if let Some(id) = id {
                        outputs.extend(self.fleet.handle(Input::Saved { id, saved }));
                    }
                }
                Output::Search { directory } => {
                    let context = Arc::clone(&self.context);
                    self.searches.spawn(async move {
                        let clones = context.dirs().clones_in(&directory).await;
                        (directory, clones)
                    });
                }
                Output::Emit(event) => {
                    // Nobody may take the events: the fleet goes on.
                    let _ = self.emitted.send(event);
                }
                Output::Answer { answer, .. } => reply = Some(answered(&self.fleet, answer)),
            }
        }
        self.publish();
        reply
    }

    /// Publishes each factory and each project that is another one than when this was last called: the one that changed, and those
    /// that a clone came to or went from with it. Publishes how this machine stands on the mesh when that changed.
    fn publish(&mut self) {
        let now = wire::directory(&self.fleet, &self.mesh);
        for change in self.published.changes_to(&now) {
            self.revision = self.revision.next();
            self.publisher.publish(self.revision, change);
        }
        self.published = now;
    }
}

/// The reply that an answer of the fleet is, in the words of its operation.
fn answered(fleet: &Fleet, answer: Answer) -> Reply {
    match answer {
        Answer::FactoryDeclared(declared) => Reply::of::<DeclareFactory>(
            declared
                .map(|factory| wire::factory(&factory))
                .map_err(wire::declare_factory_error),
        ),
        Answer::FactoryChanged(changed) => Reply::of::<ChangeFactory>(
            changed
                .map(|factory| wire::factory(&factory))
                .map_err(wire::change_factory_error),
        ),
        Answer::FactoryRemoved(removed) => Reply::of::<RemoveFactory>(
            removed
                .map(|factory| wire::factory(&factory))
                .map_err(wire::remove_factory_error),
        ),
        Answer::ProjectDeclared(declared) => Reply::of::<DeclareProject>(
            declared
                .map(|project| wire::project(fleet, &project))
                .map_err(wire::declare_error),
        ),
        Answer::ProjectChanged(changed) => Reply::of::<ChangeProject>(
            changed
                .map(|project| wire::project(fleet, &project))
                .map_err(wire::change_error),
        ),
        Answer::ProjectRemoved(removed) => Reply::of::<RemoveProject>(
            removed
                .map(|project| wire::project(fleet, &project))
                .map_err(wire::remove_error),
        ),
    }
}
