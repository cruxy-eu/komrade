# Identity: what names each thing

This document lists every entity of komrade per district of the [town plan](../townplan/README.md), and how komrade identifies each one.
It also says which of them are defined by me, which are kept, and where, and which are live state that komrade works out again whenever it starts.

The aggregates that these entities belong to are in the documents of [the domains](../domains/README.md).

## Types of entities

| Type | What it is | Identified by |
|---|---|---|
| Defined | What I declare: a factory, a project, a Komrade, a forge, the name of a machine. | A name I chose |
| Found | What exists outside komrade, and komrade reads: a repository, a branch, a commit, a worktree, a pull request, a tmux session I started by hand. | What it is called where it lives |
| Made | What komrade makes, for me or for itself: a workspace, a session, a message, a task, a review, a mark. | A name or an ID that komrade gives, or the thing it is about |
| Part of another entity | A piece of an entity, such as the anchor of a thread. | The entity it is part of |

Three rules hold for all of them.

- **A path is never an identity outside its machine.**
  A worktree is named by its path only together with its machine.
  Nothing that travels between machines, and nothing that is kept, names a change, a repository or a workspace by a path.
- **A name never names a machine.**
  A workspace, a session and an address are the same wherever their work runs, and stay the same when it runs elsewhere.
  Only the fleet names machines.
- **An identifier has a type of its own.**
  The number of a pull request never stands where the number of a comment belongs.
  Each type only holds valid values, and has [its own error](../guidelines/errors.md#a-value-object-owns-its-error).

## Entities per district

### Fleet

See [the fleet](../domains/fleet.md).

| Entity | Type | Identified by | Example |
|---|---|---|---|
| Machine | Defined | Its name, a `MachineName`, which whoever pairs it chooses. A daemon knows its own machine by its host name. | `devbox` |
| Machine, on the mesh | Found | Its `MachineId`, the public key of its daemon. It stays inside `komrade_mesh`. | `ab12…` |
| The fleet directory | Made | Nothing: there is one, and every machine holds a copy. Each entry in it is named by what it is about: a machine, a factory, a project, a Komrade. | |
| Forge | Defined, or built in | A `ForgeHost`: its host, in lowercase. | `github.com`, `forgejo.home.lan` |

### Workspaces

See [workspaces](../domains/workspaces.md).

| Entity | Type | Identified by | Example |
|---|---|---|---|
| Factory | Defined | Its name, a `FactoryName`, unique in the fleet. An alias names it too. | `acme`, `komrade` |
| Project | Defined | Its name, a `ProjectName`, unique in the fleet and not in its factory alone. An alias names it too. It replaces what a name in `[projects.<name>]` named on one machine. | `platform`, `komrade`, `gmq` |
| Repository | Found | A `Repository`: the host of its forge, its owner and its name, read from the `origin` remote. | `github.com/cruxy-eu/komrade` |
| Workspace | Made, or adopted | Its project, its folders and its `WorkspaceName`, which its hub gives, or I set when I adopt it. A name is unique in its folder and never used again, but by a clone that was [forgotten with its project](../domains/workspaces.md#removing-a-project). That clone is the same workspace again, with when it was placed, so its mail is still its own. | `komrade/fix-inbox` |
| Worktree | Found | Its machine and its path. Within its workspace, its repository: a workspace has one worktree per repository. | `laptop`, `/Users/tom/git/cruxy/komrade/fix-inbox` |
| Address | Made of the names above | What it reaches: a Komrade, a workspace, a session, or me. | `yuri`, `komrade/fix-inbox`, `claude@komrade/fix-inbox`, `tom` |

### Sessions

See [sessions](../domains/sessions.md).

| Entity | Type | Identified by | Example |
|---|---|---|---|
| Session | Made, or found | Its place and its `SessionName`, unique in its place: a workspace, or the home of a Komrade. The machine that starts it gives the name. | `claude@komrade/fix-inbox`, `yuri` |
| Free session | Made | Its machine and its `SessionName`, unique on its machine. It has no address. | `notes`, on `laptop` |
| Agent | Part of a session | Its session. A session has one agent at a time, or none. | |
| Status of a session | Part of a session | Its session. It is live, and never kept. | `working` |

### Walkie Talkie

See [the Walkie Talkie](../domains/walkie-talkie.md).

| Entity | Type | Identified by | Example |
|---|---|---|---|
| Message | Made | A `MessageId`, which the hub of the sender's factory gives, or the home of a Komrade that sends. A message keeps its ID when it is handed to another machine, so it is kept there once. | |
| Mailbox | Made | The address it belongs to. There is one per address. | `yuri` |
| Safehouse | Made | A `SafehouseId`, which the writer of the message that opened it gives. | |

### Orchestration

See [orchestration](../domains/orchestration.md).

| Entity | Type | Identified by | Example |
|---|---|---|---|
| Mission | Made | Its factory and a `MissionId`, which its hub gives. | |
| Task | Part of a mission | A `TaskId`, which its hub gives. | |
| Dispatch | Part of a task | A `DispatchId`, which its hub gives. Its number among the attempts at its task says which attempt it is. | |
| Gate | Made | Its factory and a `GateId`, which its hub gives. | |
| Board | Made | Its factory. It is worked out from the tasks, and nothing refers to it. | |

### Questions

See [questions](../domains/questions.md).

| Entity | Type | Identified by | Example |
|---|---|---|---|
| Question | Made | A `QuestionId`, which whoever asks makes of the start of the agent and of the ID that its CLI gives the dialog, so that it is the same each time. Its text never names it. I am shown its beginning and type one, which means the open one that begins so. | `q-4k2m9x7ab8c1d5e0f3g6h2j9k4m7n1p8`, shown as `q-4k2m9x7a` |

### Komrades

See [Komrades](../domains/komrades.md).

| Entity | Type | Identified by | Example |
|---|---|---|---|
| Komrade | Defined | Its name, a `KomradeName`, unique in the fleet. It belongs to one factory, which is no part of its name. | `yuri`, `vera` |
| Trigger | Part of a Komrade | Its place among the triggers of its Komrade. | |
| Home | Part of a Komrade | Its Komrade. It is a directory on its home machine. | |

### Journal

See [the journal](../domains/journal.md).

| Entity | Type | Identified by | Example |
|---|---|---|---|
| Journal | Made | A `JournalId`, which the daemon that keeps it makes with its first entry. There is one per daemon. | `7f3a9c` |
| Entry | Made | An `EntryId`: its journal and its number, which its daemon gives, one after the other. | `entry-7f3a9c-4812` |

### Review

See [changes](../domains/changes.md) and [reviewing](../domains/reviewing.md).

| Entity | Type | Identified by | Example |
|---|---|---|---|
| Change | Found | A `ChangeId`: its repository and its branch. | `github.com/cruxy-eu/komrade`, `feature/review/104-control` |
| Branch | Found | A `BranchName`, within its repository. | `feature/review/104-control` |
| Commit | Found | A `CommitId`, the hash git gives it. | `4be1c07…` |
| State of a diff | Made | A `DiffState`: a hash of the whole diff. | `c51f…` |
| Kept diff | Made | The `DiffState` of what it holds. | `c51f…` |
| Pull request | Found | Its repository and its `PullRequestNumber`, which the forge gives. A number means something on one forge, in one repository. | `github.com/cruxy-eu/komrade`, `104` |
| What a forge last said of the pull requests that concern me | Made | The `ForgeHost`. | |
| What a forge last said of a pull request | Made | The repository and the number. | |
| Stack | Made | The change at its root. It is worked out, and nothing refers to it. | |
| Marks of a change | Made | The `ChangeId` they are about. | |
| Read, seen and viewed mark | Part of the marks of a change | — | |
| Review log | Made | The `ChangeId` it is about. | |
| Review | Part of a review log | A `ReviewId`: its number within the log, from 1. | `3` |
| Thread | Part of a review log | A `ThreadId`: its number within the log. | `7` |
| Comment | Part of a thread | A `CommentId`: its number within the log. | `12` |
| Anchor, verdict, suggestion | Part of a thread or a review | — | |

### HQ

See [HQ](../domains/hq.md).

| Entity | Type | Identified by |
|---|---|---|
| Window state | Made | The window. There is one. |
| Setting | Defined | Its key in `hq.toml`. |
| Command | Part of the app | Its name, such as `mark-seen`. A key and an entry of the palette name a command by it. |
| Step of the undo history | Part of the window state | Its number, in the order in which I did them. An answer of mine is named by its question. |

### Control plane

See [control plane](control-plane.md).

| Entity | Type | Identified by | Example |
|---|---|---|---|
| Feature | Part of a daemon | Its name, which is in its path. | `review` |
| Operation | Part of a feature | Its name within its feature. | `mark-read` |
| Actor | Part of a request | Me; the ID of a session, with the address it has now when it has one; or the name of a machine. | `a1b2c3d4`, now at `claude@komrade/fix-inbox` |
| Run | Made | A run ID: random bits that the binary reads once when the daemon starts. | `9f86d081884c7d65` |
| Revision | Made | A number from one counter per feature, which rises with every change. It means something in the run that gave it. | `42` |
| Event | Part of a feature | Its variant in the feature's enum. | `ChangeMoved` |

## Identifiers

### Repository

A `Repository` is the host of a forge, an owner and a name: `github.com/cruxy-eu/komrade`.
It is read from the URL of a clone's `origin` remote, whether that is written for SSH or for HTTPS.
Case does not matter, and neither does a `.git` at the end.
It is the one identifier that both the fleet and review name, so it lives in `komrade_kernel`.

### Change

A `ChangeId` is a `Repository` and a `BranchName`.

- **It is the same on every machine**, so a session on a devbox and a pull request on a forge are about one change when they name it.
- **It does not name a pull request.**
  A branch whose pull request was merged and that gets a new pull request is one change.
- **A branch that is deleted and made again under the same name is the same change.**
  Its marks and its reviews are found again, which is what I want when an agent rebuilds a branch.

### Commit and state

A `CommitId` names a commit, and a `DiffState` names what a change holds at one moment: a hash of its whole diff.
Two commits can have one state, after a rebase that changed nothing.

| Named by a commit | Named by a state |
|---|---|
| The read mark: new commits make a change unread. The seen mark: the head I looked at and the commit it was compared with, which review's clone keeps, so the diff I saw is read again and none is kept for a mark. | A review and a thread's anchor: what I wrote about is a diff, and a rebase gives the same diff another commit. |

### Pull request number

A `PullRequestNumber` is what a forge calls a pull request, within one repository.
`#104` on GitHub and `#104` on a Forgejo are two pull requests, and so are `#104` in two repositories.
Nothing in komrade is keyed by a number alone, and nothing that komrade keeps for me is keyed by a pull request at all: marks and reviews belong to the change.

### Factory, project, workspace and session

A factory, a project, a workspace and a session are named by names, and never by a path or a machine.

- **A `FactoryName` is unique in the fleet.**
  The fleet directory holds it, with its aliases.
  An alias names the same factory in a command.
  No address names a factory.
- **A `ProjectName` is unique in the fleet**, whatever factory the project belongs to.
  The fleet directory holds it, with its aliases and its factory.
  An alias names the same project in an address and in a command: `kom/fix-inbox` is `komrade/fix-inbox`.
- **A `WorkspaceName` is given by the hub of the factory of its project.**
  The project is its namespace, so one writer hands out its names, and two machines never give the same one.
  A name that was used is never given again in its folder of its project, so a name in the journal or in an old message never comes to mean another workspace.
- **A `SessionName` is unique in its place.**
  It is what I or komrade called the session, such as `claude` or `shell`.
  The machine that starts the session gives it: a workspace is on one machine, so one writer names its sessions.
  A free session has a name unique on its machine, and no address.
- **An address is built from them**, and so lives in `komrade_kernel` with them: `yuri`, `komrade/fix-inbox`, `claude@komrade/fix-inbox`, `tom`.
  Its grammar is in [workspaces](../domains/workspaces.md#address).

What a workspace is called when its factory's hub moves is [still open](../open-questions.md#the-name-of-a-workspace-across-hubs).

### Machine

A machine has two identifiers, and each has its place.
The `MachineName` is what I chose, and it is how every other district names a machine.
The fleet says what a name may be, and the type lives in `komrade_kernel`, so every district names a machine with the same one.
The `MachineId` is the key of its daemon, and it is how the mesh knows that a machine is the one I paired.

### IDs that a hub gives

A message, a mission, a task, a dispatch and a gate each have an ID that the machine which writes it gives: the hub of its factory, or the home of a Komrade for its own mail.

- **One writer gives the IDs of what it writes**, so no two machines give the same one, and nothing is merged.
- **An ID is a counter of its writer**, kept with what it counts, because a sans-IO crate has no randomness.
  *Assumed*: the IDs of orchestration are drawn by the server of the hub and handed to its core, as `task-` and 16 characters, so nothing that counts has to be kept next to the missions.
- **An ID travels with what it names.**
  A message handed to another machine keeps its ID, so a second handing over is known as the same message.

### Journal entry

An entry is named by its journal and its number, `entry-7f3a9c-816`.
A daemon numbers its own entries one after the other, from 1, also when it starts again, and gives a number twice only when its first entry [was not kept](../domains/journal.md#how-an-entry-is-kept).
A journal has an ID, six random characters made with its first entry, so a number means something next to it: a machine with another archive has another journal.
Within one machine the order is the number, and across machines it is the time.

### Numbers within a review log

A review, a thread and a comment are numbered within the [review log](../domains/reviewing.md#aggregates) of their change, from 1, in the order they were made.
A number is never used again in its log.
An entity inside an aggregate needs no identity outside it, and a counter needs no randomness, which a sans-IO crate does not have.

Outside its log, a thread is named by its change and its number.

### Revision and run

A [revision](control-plane.md#revisions) says which state of a feature's live state someone saw.
A run is one life of a daemon.
Revisions start again with every run, so a revision means something only with its run, and nothing keeps one.

## Defined, kept and live

What komrade knows falls into three kinds, by where it lives and what a restart does to it.

| Kind | What it is | Where | A restart |
|---|---|---|---|
| **Definition** | What I declare. komrade reads it, and writes it only when I tell it to. | `~/.config/komrade/config.toml` and `hq.toml` on each machine, and the fleet directory, a copy on every machine | Reads it again. |
| **Kept state** | What komrade made and must not lose. | The [archive](../domains/reviewing.md#the-archive) of the machine that writes it, and the journal of each daemon | Loads it. |
| **Live state** | What komrade works out from the world, and can work out again. | Memory | Starts empty, and fills from tmux, git, the fleet and what was kept. |

Every piece of state has one writer, and lives on its writer's machine.

| Thing | Kind | Lives on, written by |
|---|---|---|
| Machines and their keys, factory to hub, project to factory, Komrade to factory and to home | Definition | The fleet directory, a copy on every machine. Any machine writes it, and the later write of an entry wins. |
| A factory: its hub, who works its board | Definition | The fleet directory. |
| A project: its factory, its repositories, its default set, its codes, its directory on each machine | Definition | The fleet directory. |
| A Komrade: its home, its agent CLI and model, its triggers | Definition | The fleet directory, for where it lives. The rest on its home machine. |
| Forges, review's settings, the settings of the app | Definition | The configuration of each machine. |
| Workspaces: their names, their placement, what each should be | Kept | The archive of the hub of their factory, written by the hub alone. |
| Sessions: their places, their names, what each was started with | Kept | The machine that runs them, in `SessionStore`, which its archive fills. |
| The key that signs the tokens of the sessions | Kept, made once | The machine that runs them, in `TokenKeyStore`, which its archive fills. |
| What I am called | Kept | The fleet directory. |
| Missions, tasks, dispatches, gates | Kept | The archive of the hub of their factory. |
| The mailboxes of a factory's sessions and workspaces, and its safehouses | Kept | The archive of the hub of the factory. |
| A Komrade's mailbox and its memory | Kept | Its home machine. komrade never reads its memory. |
| Marks, kept diffs, review logs | Kept | The archive. Proposed: of the hub of the factory of the change ([open](../open-questions.md#where-reviews-live)). |
| What forges last said | Kept, so that it is there when a forge is not | The archive of the daemon that asks the forge. |
| The journal | Kept | Each daemon, for what happened there. |
| What runs: directories, worktrees, tmux sessions, agents | Live. tmux, git and the file system are the truth. | The machine that runs it, which reports it to the hub. |
| The status of a session | Live. Never kept. | The machine of the session, from the hooks of its agent. |
| Changes, stacks, the inbox | Live. Built from the workspaces and what forges say, as it arrives. | The daemon that runs review. |
| The commits of a pull request | Kept, once fetched | Review's clones. |
| Content | Live, for a change that someone has open. Read from review's clones, and from what forges say. | The daemon that runs review. |
| The fleet view | Live. The merge of what every hub and machine last said, each with since when. | My home. |
| Revisions, the run, followers | Live. | Each daemon. |
| What I look at: the selection, the panels, the undo history | Live. | The app. |
| Recently opened, and the layout of each workspace | Kept. | The app. |

- **A definition holds what a person declares, and nothing else.**
  No file of configuration holds an ID that komrade made.
- **Kept state names things by identifiers that survive**: a `ChangeId`, a `DiffState`, a `Repository`, an address, an ID that a hub gave.
  It never names a path, a revision or a run.
- **Live state is never the only copy of something I did.**
  A mark, a comment and a message are kept before the operation that made them is answered.
  When one cannot be kept, a comment and a message are refused, and a mark holds until the daemon stops: without it I see something once more, and nobody can write my words again.
- **What a machine finds is never kept.**
  A worktree, a tmux session and the status of a session are found again after a restart, and the hub holds only what each should be.

## Not decided yet

- Whether a change should be the same change after its branch was deleted and made again.
  This document says yes.
- [Where reviews live](../open-questions.md#where-reviews-live), and with it which daemon gives the numbers of a review log.
- [What a workspace is called across hubs](../open-questions.md#the-name-of-a-workspace-across-hubs).
