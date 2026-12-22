//! The edge of the workspaces inside a daemon.
//!
//! One task owns the state machine of the workspaces, `komrade_workspaces::Workspaces`: it hands it one input at a
//! time and carries out what it returns. What an output asks for, of the store or of git, runs on a task of its own,
//! and its end is the next input. So a clone that takes minutes holds up no other request, and nothing holds up a
//! snapshot.
//!
//! It starts with the factories that this daemon is the hub of, and is told what becomes of them
//! ([`WorkspacesServer::state_factory`], [`WorkspacesServer::factory_gone`]).
//! When one is new, or has another directory, it searches the directories of all of them once.
//! What was cut off before the daemon started is finished after that, once for each workspace, and how that went is
//! logged.
//!
//! Each time the tree is another one, it publishes what is, each part under the next revision, before the request that
//! made it so is answered.
//!
//! | Type | Is |
//! |---|---|
//! | [`WorkspacesContext`] | The parts the workspaces are handed: their stores, the worktrees of this machine, its name, and how branches are named. |
//! | [`WorkspacesServer`] | The handle of the task: what the control server mounts. |
//! | [`WorkspacesEvents`] | What the workspaces tell without being asked, for the daemon to put on its bus. |
//!
//! # IO
//!
//! This crate is part of the IO edge: it runs a task and its channels on Tokio.
//! The mapping to the wire is sans-IO code.

mod wire;

use std::collections::{BTreeMap, BTreeSet};
use std::mem;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use chrono::Utc;
use komrade_control_api::{Revision, RunId, Snapshot};
use komrade_control_server::{FeatureServer, Publisher, Reply, SnapshotError, SnapshotResult};
use komrade_kernel::{FactoryName, MachineName, WorkspaceAddress};
use komrade_workspaces::{
    Answer, BranchNaming, Checkouts, FoundCheckouts, HubFactory, IfWorkIsLost, Input, Output,
    ReadWorktreeError, RemoveWorktreeError, Request, RequestId, WorkAt, WorkspaceStore,
    WorkspaceStores, Workspaces, WorkspacesEvent,
};
use komrade_workspaces_api::{
    AdoptWorktree, RemoveWorkspace, StartWorkspace, Tree, TreeChange, WorkspacesOperation,
};
use tokio::sync::{mpsc, oneshot};
use tokio::task::JoinSet;

/// The parts the workspaces of a daemon are handed.
pub trait WorkspacesContext: Send + Sync + 'static {
    /// The stores of the workspaces: the archive of the daemon, of which they see their own.
    type Stores: WorkspaceStores + 'static;

    /// The worktrees of this machine.
    type Checkouts: Checkouts + 'static;

    fn stores(&self) -> &Self::Stores;

    fn checkouts(&self) -> &Self::Checkouts;

    fn this_machine(&self) -> MachineName;

    /// How the branch of a new workspace is named after its prompt.
    fn branch_naming(&self) -> BranchNaming;
}

/// The workspaces inside a daemon: the handle of the task that owns them. A clone reaches the same task.
#[derive(Clone)]
pub struct WorkspacesServer {
    messages: mpsc::UnboundedSender<Message>,
    publisher: Arc<Publisher<TreeChange>>,
}

/// What the workspaces tell without being asked, in the order in which it happened.
///
/// The daemon takes every event and puts it on its bus; events that nobody takes wait here.
pub struct WorkspacesEvents {
    events: mpsc::UnboundedReceiver<WorkspacesEvent>,
}

impl WorkspacesEvents {
    /// The next event. Waits until there is one, and is `None` once the workspaces are gone.
    pub async fn next(&mut self) -> Option<WorkspacesEvent> {
        self.events.recv().await
    }
}

/// What the task of the workspaces takes, one at a time.
enum Message {
    Operation(WorkspacesOperation, oneshot::Sender<Reply>),
    Snapshot(oneshot::Sender<Snapshot<Tree>>),
    FactoryStated(HubFactory),
    FactoryGone(FactoryName),
}

impl WorkspacesServer {
    /// Starts the task that owns the workspaces over `context`, on the runtime that the caller runs on, as the hub of
    /// `factories`: every one, because the first tree that is stated has these alone.
    ///
    /// The snapshots of its live state name `run`, the run of the daemon.
    /// Its events come out of the [`WorkspacesEvents`] it returns.
    pub fn start<C: WorkspacesContext>(
        context: C,
        factories: Vec<HubFactory>,
        run: RunId,
    ) -> (Self, WorkspacesEvents) {
        let (messages, inbox) = mpsc::unbounded_channel();
        let (emitted, events) = mpsc::unbounded_channel();
        let publisher = Arc::new(Publisher::new());
        let task = Task {
            workspaces: Workspaces::new(context.this_machine(), context.branch_naming()),
            context: Arc::new(context),
            work: JoinSet::new(),
            replies: BTreeMap::new(),
            directories: BTreeMap::new(),
            search: Search::None,
            asked_to_finish: BTreeSet::new(),
            emitted,
            publisher: Arc::clone(&publisher),
            run,
            published: Tree::default(),
            revision: Revision::INITIAL,
            next_request: 0,
        };
        tokio::spawn(task.run(factories, inbox));
        (
            Self {
                messages,
                publisher,
            },
            WorkspacesEvents { events },
        )
    }

    /// This daemon is the hub of `factory`: it was declared, or changed.
    pub fn state_factory(&self, factory: HubFactory) {
        // The task is gone when it failed, which it logged, and every operation says so.
        let _ = self.messages.send(Message::FactoryStated(factory));
    }

    /// The factory `name` was removed, or has another hub. Its worktrees and what was kept of it stay as they are.
    pub fn factory_gone(&self, name: FactoryName) {
        let _ = self.messages.send(Message::FactoryGone(name));
    }
}

impl FeatureServer for WorkspacesServer {
    type Feature = komrade_workspaces_api::Workspaces;

    async fn carry_out(&self, operation: WorkspacesOperation) -> Reply {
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

    async fn snapshot(&self) -> SnapshotResult<Tree> {
        let (answer, answered) = oneshot::channel();
        if self.messages.send(Message::Snapshot(answer)).is_err() {
            return Err(SnapshotError::Unavailable.into());
        }
        answered
            .await
            .map_err(|_| SnapshotError::Unavailable.into())
    }

    fn publisher(&self) -> &Publisher<TreeChange> {
        &self.publisher
    }

    fn followers_changed(&self, _: usize) {}
}

/// What the task holds.
struct Task<C> {
    context: Arc<C>,
    workspaces: Workspaces,
    /// What outputs asked for, and the search.
    work: JoinSet<Done>,
    /// Who waits for the answer to each request.
    replies: BTreeMap<RequestId, oneshot::Sender<Reply>>,
    /// The directory of each factory on this machine.
    directories: BTreeMap<FactoryName, Option<PathBuf>>,
    search: Search,
    /// What was cut off and is finished in this run, or was tried.
    asked_to_finish: BTreeSet<WorkspaceAddress>,
    emitted: mpsc::UnboundedSender<WorkspacesEvent>,
    publisher: Arc<Publisher<TreeChange>>,
    run: RunId,
    /// The live state as it was last published.
    published: Tree,
    /// The revision of the last change published.
    revision: Revision,
    next_request: u64,
}

/// The end of a piece of work.
enum Done {
    /// What an output asked for, as the input that answers it.
    Asked(Box<Input>),
    Searched(FoundCheckouts),
}

/// The search for worktrees, of which one runs at a time.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Search {
    None,
    Running,
    /// It runs, and what it finds may be wrong already: worktrees came or went, or a directory did. It is done again.
    Outdated,
}

impl<C: WorkspacesContext> Task<C> {
    /// Starts with `factories`, then takes one message or the end of one piece of work at a time until every handle is
    /// gone.
    async fn run(
        mut self,
        factories: Vec<HubFactory>,
        mut inbox: mpsc::UnboundedReceiver<Message>,
    ) {
        self.directories.extend(
            factories
                .iter()
                .map(|factory| (factory.name.clone(), factory.directory.clone())),
        );
        self.take(Input::Started { factories });
        self.search();
        loop {
            tokio::select! {
                message = inbox.recv() => match message {
                    Some(message) => self.hear(message),
                    None => return,
                },
                Some(done) = self.work.join_next() => match done {
                    Ok(Done::Asked(input)) => self.take(*input),
                    Ok(Done::Searched(checkouts)) => self.searched(checkouts),
                    Err(error) => {
                        // The request that waits for it would wait for good, and hold up all the others.
                        tracing::error!(%error, "work on the workspaces broke off, so they are unavailable");
                        return;
                    }
                },
            }
        }
    }

    fn hear(&mut self, message: Message) {
        match message {
            Message::Operation(operation, reply) => {
                let id = self.next_id();
                self.replies.insert(id, reply);
                let request = wire::request(operation);
                self.take(Input::Asked { id, request });
            }
            Message::Snapshot(answer) => {
                let _ = answer.send(Snapshot {
                    run: self.run,
                    revision: self.revision,
                    state: self.published.clone(),
                });
            }
            Message::FactoryStated(factory) => {
                let known = self
                    .directories
                    .insert(factory.name.clone(), factory.directory.clone());
                let is_to_be_searched = known.as_ref() != Some(&factory.directory);
                self.take(Input::FactoryStated { factory });
                if is_to_be_searched {
                    self.search();
                }
            }
            Message::FactoryGone(name) => {
                self.directories.remove(&name);
                self.take(Input::FactoryGone { name });
            }
        }
    }

    fn next_id(&mut self) -> RequestId {
        self.next_request += 1;
        RequestId::new(self.next_request)
    }

    /// Hands `input` to the workspaces, and carries out what follows.
    fn take(&mut self, input: Input) {
        let changes_worktrees = matches!(
            input,
            Input::Cloned { .. } | Input::WorktreesMade { .. } | Input::WorktreesRemoved { .. }
        );
        if changes_worktrees && self.search == Search::Running {
            self.search = Search::Outdated;
        }
        for output in self.workspaces.handle(input, Utc::now()) {
            self.carry_out(output);
        }
        self.finish_what_was_cut_off();
    }

    /// Asks to finish what was cut off before this daemon started, each once.
    fn finish_what_was_cut_off(&mut self) {
        let cut_off: Vec<_> = self
            .workspaces
            .unfinished()
            .map(|workspace| workspace.address.clone())
            .filter(|address| !self.asked_to_finish.contains(address))
            .collect();
        self.asked_to_finish.extend(cut_off.iter().cloned());
        for workspace in cut_off {
            tracing::info!(%workspace, "what was cut off of the workspace is finished");
            let id = self.next_id();
            let request = Request::Finish { workspace };
            self.take(Input::Asked { id, request });
        }
    }

    /// Searches the directories of the factories, or does so again when it is at it.
    fn search(&mut self) {
        if self.search != Search::None {
            self.search = Search::Outdated;
            return;
        }
        self.search = Search::Running;
        let all: BTreeSet<PathBuf> = self.directories.values().flatten().cloned().collect();
        // What is below another is searched with that one.
        let outermost: Vec<_> = all
            .iter()
            .filter(|directory| {
                !directory
                    .ancestors()
                    .skip(1)
                    .any(|above| all.contains(above))
            })
            .cloned()
            .collect();
        let context = Arc::clone(&self.context);
        self.work.spawn(async move {
            let mut found = FoundCheckouts::default();
            for directory in outermost {
                let FoundCheckouts {
                    worktrees,
                    bare_clones,
                } = context.checkouts().find(&directory).await;
                found.worktrees.extend(worktrees);
                found.bare_clones.extend(bare_clones);
            }
            Done::Searched(found)
        });
    }

    fn searched(&mut self, checkouts: FoundCheckouts) {
        match mem::replace(&mut self.search, Search::None) {
            Search::Outdated => self.search(),
            Search::Running | Search::None => self.take(Input::Found { checkouts }),
        }
    }

    /// Carries out `output`. What it asks for is done elsewhere, and comes back as an input.
    fn carry_out(&mut self, output: Output) {
        let context = Arc::clone(&self.context);
        match output {
            Output::Load { factory } => self.spawn(async move {
                let loaded = context.stores().workspaces().load(&factory).await;
                if let Err(error) = &loaded {
                    tracing::error!(%factory, %error, "the workspaces of the factory are not known");
                }
                Input::Loaded { factory, loaded }
            }),
            Output::Save { id, workspace } => self.spawn(async move {
                let saved = context.stores().workspaces().save(&workspace).await;
                if let Err(error) = &saved {
                    tracing::error!(workspace = %workspace.address, %error, "the workspace was not kept");
                }
                Input::Saved { id, saved }
            }),
            Output::Forget { id, workspace } => self.spawn(async move {
                let forgotten = context.stores().workspaces().remove(&workspace).await;
                if let Err(error) = &forgotten {
                    tracing::error!(%workspace, %error, "the record of the workspace was not removed");
                }
                Input::Forgotten { id, forgotten }
            }),
            Output::Clone { url, path } => self.spawn(async move {
                let cloned = context.checkouts().make_clone(&url, &path).await;
                Input::Cloned { path, cloned }
            }),
            Output::ReadTaken { id, clones, folder } => self.spawn(async move {
                let taken = context.checkouts().taken(&clones, &folder).await;
                Input::TakenRead { id, taken }
            }),
            Output::MakeWorktrees { id, worktrees } => self.spawn(async move {
                let mut made = Ok(());
                for worktree in &worktrees {
                    made = context.checkouts().make(worktree).await;
                    if made.is_err() {
                        break;
                    }
                }
                Input::WorktreesMade { id, made }
            }),
            Output::ReadWork {
                id,
                worktrees,
                within,
            } => self.spawn(async move {
                let work = read_work(context.checkouts(), &worktrees, &within).await;
                Input::WorkRead { id, work }
            }),
            Output::RemoveWorktrees {
                id,
                worktrees,
                within,
                directory_above,
                if_work_is_lost,
            } => self.spawn(async move {
                let checkouts = context.checkouts();
                let removed = remove(checkouts, &worktrees, &within, if_work_is_lost).await;
                if let (Ok(()), Some(directory)) = (&removed, directory_above) {
                    checkouts.remove_if_empty(&directory).await;
                }
                Input::WorktreesRemoved { id, removed }
            }),
            Output::Emit(event) => {
                if let WorkspacesEvent::TreeStated { tree, .. } = &event {
                    self.publish(wire::tree(tree));
                }
                // Nobody may take the events: the workspaces go on.
                let _ = self.emitted.send(event);
            }
            Output::Answer { id, answer } => self.answer(id, answer),
        }
    }

    fn spawn(&mut self, work: impl Future<Output = Input> + Send + 'static) {
        self.work
            .spawn(async move { Done::Asked(Box::new(work.await)) });
    }

    /// Publishes each part of the tree that is another one than when this was last called.
    fn publish(&mut self, now: Tree) {
        for change in self.published.changes_to(&now) {
            self.revision = self.revision.next();
            self.publisher.publish(self.revision, change);
        }
        self.published = now;
    }

    /// Hands `answer` to the client that asked, or logs it: what was cut off is finished for nobody.
    fn answer(&mut self, id: RequestId, answer: Answer) {
        let Some(reply) = self.replies.remove(&id) else {
            match answer {
                Answer::Started(Err(error)) => {
                    tracing::warn!(%error, "a workspace that was cut off is not finished");
                }
                Answer::Ended(Err(error)) => {
                    tracing::warn!(%error, "a workspace that was cut off is not finished");
                }
                Answer::Started(Ok(workspace)) | Answer::Ended(Ok(workspace)) => {
                    tracing::info!(workspace = %workspace.address, "the workspace is finished");
                }
                Answer::Adopted(_) | Answer::NothingToFinish { .. } => {}
            }
            return;
        };
        let listed = |workspace| wire::workspace(&self.workspaces.listed(&workspace));
        let answered = match answer {
            Answer::Started(started) => {
                Reply::of::<StartWorkspace>(started.map(listed).map_err(wire::start_error))
            }
            Answer::Adopted(adopted) => {
                Reply::of::<AdoptWorktree>(adopted.map(listed).map_err(wire::adopt_error))
            }
            // Archiving has the same answer and the same error.
            Answer::Ended(ended) => {
                Reply::of::<RemoveWorkspace>(ended.map(listed).map_err(wire::end_error))
            }
            // No operation asks to finish.
            Answer::NothingToFinish { .. } => Reply::unavailable(),
        };
        // A client that stopped waiting is gone.
        let _ = reply.send(answered);
    }
}

/// The work in each of `worktrees`, or why the first that could not be read could not.
async fn read_work(
    checkouts: &impl Checkouts,
    worktrees: &[PathBuf],
    within: &Path,
) -> Result<Vec<WorkAt>, ReadWorktreeError> {
    let mut work = Vec::new();
    for path in worktrees {
        work.push(checkouts.work_in(path, within).await?);
    }
    Ok(work)
}

/// Removes `worktrees` one after another, up to the first that stays.
async fn remove(
    checkouts: &impl Checkouts,
    worktrees: &[PathBuf],
    within: &Path,
    if_work_is_lost: IfWorkIsLost,
) -> Result<(), RemoveWorktreeError> {
    for path in worktrees {
        checkouts.remove(path, within, if_work_is_lost).await?;
    }
    Ok(())
}
