# Identity: what names each thing

This document lists every entity of komrade per district of the [town plan](../townplan/README.md), and how komrade identifies each one.
It also says which of them are defined by me, which are kept, and which are live state that komrade works out again whenever it starts.

The aggregates that these entities belong to are in the documents of [the domains](../domains/README.md).

## Types of entities

| Type | What it is | Identified by |
|---|---|---|
| Defined | What I write in a configuration file: a project, a forge, the name of a machine. | A name I chose |
| Found | What exists outside komrade, and komrade reads: a repository, a branch, a commit, a worktree, a pull request. | What it is called where it lives |
| Made | What komrade makes, for me or for itself: a session, a review, a thread, a mark. | An ID that komrade gives, or the thing it is about |
| Part of another entity | A piece of an entity, such as the anchor of a thread. | The entity it is part of |

Two rules hold for all of them.

- **A path is never an identity outside its machine.**
  A worktree is named by its path only together with its machine.
  Nothing that travels between machines, and nothing that is kept, names a change or a repository by a path.
- **An identifier has a type of its own.**
  The number of a pull request never stands where the number of a comment belongs.
  Each type only holds valid values, and has [its own error](../guidelines/errors.md#a-value-object-has-its-own-error).

## Entities per district

### Fleet

See [fleet](../domains/fleet.md).

| Entity | Type | Identified by | Example |
|---|---|---|---|
| Machine | Defined | Its name, a `MachineName`, which whoever adds it chooses. A daemon knows its own machine by its host name. | `devbox` |
| Machine, on the mesh | Found | Its `MachineId`, the public key of its daemon. It stays inside `komrade-net`. | `ab12…` |
| Forge | Defined, or built in | Its host. | `github.com`, `forgejo.home.lan` |
| Repository | Found | A `Repository`: the host of its forge, its owner and its name, read from the `origin` remote. | `github.com/cruxy-eu/komrade` |
| Project | Defined | Its name in `[projects.<name>]`, on one machine. | `cruxy/komrade` |
| Worktree | Found | Its machine and its path. | `laptop`, `/Users/tom/git/cruxy/komrade/main` |
| Session | Made | Its `SessionId`, given when it is made: random, so it is the same session on every machine that hears of it. | `a1b2c3d4` |
| Resource of the declared fleet, later | Made | Its kind and its name: a machine by its `MachineName`, a session by its `SessionId`, a factory by its name. | `factory`, `komrade` |
| Overview, fleet view | Made | The daemon that holds it. There is one. | |

### Review

See [changes](../domains/changes.md) and [reviewing](../domains/reviewing.md).

| Entity | Type | Identified by | Example |
|---|---|---|---|
| Change | Found | A `ChangeId`: its repository and its branch. | `github.com/cruxy-eu/komrade`, `feature/review/104-control` |
| Branch | Found | A `BranchName`, within its repository. | `feature/review/104-control` |
| Commit | Found | A `CommitId`, the hash git gives it. | `4be1c07…` |
| Checkout | Found | Its machine and its worktree. It is part of the change of its branch. | `laptop`, `…/komrade/control-api` |
| State of a diff | Made | A `DiffState`: a hash of the whole diff. | `c51f…` |
| Kept diff | Made | The `DiffState` of what it holds. | `c51f…` |
| Pull request | Found | Its repository and its `PullRequestNumber`, which the forge gives. A number means something on one forge, in one repository. | `github.com/cruxy-eu/komrade`, `104` |
| What a forge last said of a repository | Made | The repository. | |
| What a forge last said of a pull request | Made | The repository and the number. | |
| Stack | Made | The change at its root. It is worked out, and nothing refers to it. | |
| Marks of a change | Made | The `ChangeId` they are about. | |
| Read, seen and viewed mark | Part of the marks of a change | — | |
| Review log | Made | The `ChangeId` it is about. | |
| Review | Part of a review log | A `ReviewId`: its number within the log, from 1. | `3` |
| Thread | Part of a review log | A `ThreadId`: its number within the log. | `7` |
| Comment | Part of a thread | A `CommentId`: its number within the log. | `12` |
| Anchor, verdict, suggestion | Part of a thread or a review | — | |

### Factory, later

See [factories](../domains/factory.md).
Their entities are not designed here.
Two things are fixed.
A factory is declared for the whole fleet, and named by its name there.
The link from an issue to its changes is in the sessions that the factory declares: each names its owner, its repository and its branch, and only the factory writes that.

### HQ

See [HQ](../domains/hq.md).

| Entity | Type | Identified by |
|---|---|---|
| Window state | Made | The window. There is one. |
| Setting | Defined | Its key in `hq.toml`. |
| Command | Part of the app | Its name, such as `mark-seen`. A key and an entry of the palette name a command by it. |
| Step of the undo history | Part of the window state | Its place in the history. |

### Control plane

See [control plane](control-plane.md).

| Entity | Type | Identified by | Example |
|---|---|---|---|
| Feature | Part of a daemon | Its name, which is in its path. | `review` |
| Operation | Part of a feature | Its name within its feature. | `mark-read` |
| Run | Made | A run ID: random bits that the binary reads once when the daemon starts. | `9f86d081884c7d65` |
| Revision | Made | A number from one counter per feature, which rises with every change. It means something in the run that gave it. | `42` |
| Event | Part of a feature | Its variant in the feature's enum. | `ChangeMoved` |

## Identifiers

### Repository

A `Repository` is the host of a forge, an owner and a name: `github.com/cruxy-eu/komrade`.
It is read from the URL of a clone's `origin` remote, whether that is written for SSH or for HTTPS.
Case does not matter, and neither does a `.git` at the end.
It is the one identifier that both the fleet and review name, so it lives in `komrade-kernel`.

### Change

A `ChangeId` is a `Repository` and a `BranchName`.

- **It is the same on every machine**, so a checkout on a devbox and a pull request on a forge are about one change when they name it.
- **It does not name a pull request.**
  A change is there before its pull request and without one.
  A branch whose pull request was merged and that gets a new pull request is one change.
- **A branch that is deleted and made again under the same name is the same change.**
  Its marks and its reviews are found again, which is what I want when an agent rebuilds a branch.

### Commit and state

A `CommitId` names a commit, and a `DiffState` names what a change holds at one moment: a hash of its whole diff.
Two commits can have one state, after a rebase that changed nothing, and one commit can have many, while something is uncommitted.

| Named by a commit | Named by a state |
|---|---|
| The read mark: new commits make a change unread. | The seen mark, a review and a thread's anchor: what I saw may have been uncommitted. |

### Pull request number

A `PullRequestNumber` is what a forge calls a pull request, within one repository.
`#104` on GitHub and `#104` on a Forgejo are two pull requests, and so are `#104` in two repositories.
Nothing in komrade is keyed by a number alone, and nothing that komrade keeps for me is keyed by a pull request at all: marks and reviews belong to the change.

### Session and machine

A `SessionId` is given when a session is made, by the daemon that makes or declares it.
It is random and long enough to name one session in the whole fleet, so a declared session and the session on its machine have the same ID, and a session is named the same way from every machine.
The machine it runs on is where it is, and no part of its name.

A machine has two identifiers, and each has its place.
The `MachineName` is what I chose, and it is how every other district names a machine.
The `MachineId` is the key of its daemon, and it is how the mesh knows that a machine is the one I added.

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

What komrade knows falls into four kinds, by where it lives and what a restart does to it.

| Kind | What it is | Where | A restart |
|---|---|---|---|
| **Definition** | What I wrote, as text, about one machine or one app. komrade reads it and never writes it. | `~/.config/komrade/config.toml`, `machines.toml`, `hq.toml` | Reads it again. |
| **Declared state**, later | What I want of the whole fleet: its machines, its sessions, its factories, each with a status that the machine running it writes. | The workspace of every daemon | Loads it, and catches up with the others. |
| **Kept state** | What komrade made and must not lose. | The [workspace](../domains/reviewing.md#the-workspace), the session registry | Loads it. |
| **Live state** | What komrade works out from the world, and can work out again. | Memory | Starts empty, and fills from git, the fleet and what was kept. |

| Thing | Kind |
|---|---|
| Projects, forges, review's settings | Definition |
| The machines a daemon trusts and reaches | Definition, written by `komrade machine add` |
| Which sessions and factories there are, where each is placed, and whether it runs or is suspended | Declared state, later. Never a file on a machine. |
| What each machine runs, and whether it answers | The status of the declared state, later: written by that machine, and live in meaning. |
| The settings of the app | Definition, written by the app's settings screen |
| Sessions | Kept, by the registry of their machine |
| Marks, kept diffs, review logs | Kept, in the workspace |
| What forges last said | Kept, in the workspace, so that it is there when a forge is not |
| Checkouts, changes, their states, stacks, the inbox | Live. Read from git and the fleet. |
| Content | Live. Read from git, and from what forges last said. |
| The fleet view | Live. Read from each machine. |
| Revisions, the run, followers | Live. |
| What I look at: the selection, the panels, the undo history | Live, in the app. |
| Recently opened | Kept, by the app. |

- **A definition holds what a person writes, and nothing else.**
  No file of configuration holds an ID that komrade made.
- **Kept state names things by identifiers that survive**: a `ChangeId`, a `DiffState`, a `Repository`.
  It never names a worktree, a revision or a run.
- **Live state is never the only copy of something I did.**
  A mark and a comment are kept before the operation that made them is answered.

## Not decided yet

- Whether a change should be the same change after its branch was deleted and made again.
  This document says yes.
- [Where reviews live with several factories](../open-questions.md#where-reviews-live-with-several-factories), and with it which daemon gives the numbers of a review log.
- [Where the declared state lives](../open-questions.md#where-the-declared-state-lives).
