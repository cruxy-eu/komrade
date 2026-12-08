# Town plan

The town plan splits komrade into districts.
Each district owns a set of concepts and a clear responsibility.
Districts talk to each other through narrow, named contracts, and tell each other what happened through events that the daemon routes.

## Map

```mermaid
flowchart TB
  subgraph surfaces["HQ, the desktop app"]
    DA["Inbox · Strip · Diff · Overview · ⌘K · Settings"]
  end

  subgraph core["Core"]
    RV["Review<br/>changes · stacks · inbox · marks · content · reviews"]
  end

  subgraph support["Supporting"]
    FL["Fleet<br/>machines · sessions · worktrees · projects"]
  end

  subgraph generic["Generic"]
    CP["Control plane<br/>features · operations · live streams · revisions"]
    HO["Daemon<br/>composition root · event bus · service · health"]
    WS[("Workspace<br/>the stores · SQLite")]
  end

  subgraph forges["Forges"]
    AG["GitHub's adapter<br/>komrade_review_github"]
    AF["Forgejo's adapter (later)<br/>komrade_review_forgejo"]
    KG["komrade-github"]
    GH(["GitHub"])
    FJ(["Forgejo"])
    AG --> KG --> GH
    AF -.-> FJ
  end

  subgraph later["Later"]
    FA["Factories<br/>each: issues · workflows · orchestrator · agents"]
  end

  KE["Shared kernel<br/>Repository · SessionId"]

  DA -->|operations| CP
  CP -->|live stream| DA
  CP -->|carries| RV
  CP -.->|carries, later| FL
  FL -.->|which session works on which branch, an event, later| HO
  HO -->|routes events| RV
  GIT["git<br/>in review's own clones"] -->|what a pull request holds| RV
  AG -->|my pull requests, asked when I look| RV
  AF -.->|my pull requests, told by webhooks| RV
  HO -->|mounts| RV
  FA -.->|starts sessions| FL
  RV -.->|verdicts, routed by the daemon to the factory of the change| FA
  FA -.->|keeps issues in| WS
  RV -->|keeps marks and reviews in| WS
  HO -->|runs| FL
  HO -->|hosts| CP
  RV --- KE
  FL --- KE
```

## Districts

| District | Type | Owns | Responsibility |
|---|---|---|---|
| [Review](../domains/changes.md) | Core | Change, Stack, Pull request, Inbox, Feed, [Mark, Content, Diff, Thread, Review](../domains/reviewing.md) | Knows the pull requests that concern me, what each changes, how they stack, what I read and saw, and what is new since. Holds what I wrote about them: komrade is where reviews live. |
| [HQ](../domains/hq.md) | Core | Selection, Panel, Focus mode, Command palette, Keymap, Setting, Recently opened | Shows review and takes my keys. It holds what I look at, and nothing about changes that review does not tell it. |
| [Fleet](../domains/fleet.md) | Supporting | Machine, Mesh, Session, Worktree, Project, Overview, Fleet view | Runs sessions in tmux, in worktrees, on any number of machines, and says where each one is. Later it takes what I declare for the whole fleet and makes each machine do its part: [a sketch](../architecture/fleet.md#the-declared-fleet-a-sketch). See [sessions, machines and the mesh](../architecture/fleet.md). |
| [Control plane](../architecture/control-plane.md) | Generic | Feature, Operation, Answer, Live stream, Snapshot, Change, Revision, Run, Follower | Carries operations and live state between a daemon and its clients, the same way for every feature. |
| [Daemon](../architecture/README.md#the-daemon-hosts) | Generic | Composition root, Mount, [Event bus](../architecture/events.md), Service, Health | Runs on every machine, builds each feature from its parts, hosts the control plane and routes the events of one feature to another. |
| [Workspace](../domains/reviewing.md#the-workspace) | Generic | Store, Workspace context | Keeps what komrade must not lose: marks, what forges last said, reviews, and later the factory's issues. One context defines every store, and what is behind a store can be swapped. |
| [Factories](../domains/factory.md), later | Core | Factory, Issue, Workflow, Orchestrator, Agent | Turn work orders into changes by themselves. There can be several, each with its own issues (the backlog), workflows and orchestrator (the production lines) and agents (the workers), and each on one machine. Reviews are their quality control, and are not their own. |
| [Forges](../domains/changes.md#forges) | Generic | Forge, the adapter of each kind of forge | Are where pull requests live: GitHub now, Forgejo later. Optional sources: each adds what it knows, behind [its own adapter](#every-forge-sits-behind-its-own-adapter), and review works without any. |

The core districts are what this design is for.
The supporting district exists already, and serves the core.
The generic districts solve problems that are not specific to reviewing changes.

A part marked *later* is future work.
The [plan](../plan.md) says in which step it arrives.

The **shared kernel** is no district.
It holds the two identifiers that more than one district names: the [`Repository`](../domains/fleet.md#repository) and the `SessionId`.

Factories are a district of a later komrade.
They are on the map so that their contracts with the others are settled now, and nothing else about them is designed here.

## Relationships

### Review is downstream of the forges

A forge tells review which pull requests concern me, through the [feed](../domains/changes.md#the-feed) that the adapter of that forge fills, and review follows that feed as a stream.
A pull request makes a change known: it is attached to the rows that name its repository and its branch, listed in the stacks under them, and has an item of its own when no checkout has its branch.

An agent is followed through its session, and the draft pull request it opens when it starts.
That is a convention of the agent, and review only shows the draft.

### Review is downstream of the sessions

The fleet knows nothing of review, and review asks the fleet for nothing.
The inbox of review is generic: groups of rows, which a source states.
Review knows no session and no worktree: it knows a row, and what is attached to it.

The sessions are a [source of rows](../domains/changes.md#what-the-sessions-state): a stream that states the whole of what it has, with the moment that is as of.
In the first milestone the daemon is that source itself, for its own machine, from what its overview knows.
Review joins a row to a pull request by the branch that is attached to it, and passes sessions and worktrees on, as they were attached, to whoever shows the inbox.

### Review reads a pull request through git

What a pull request changes is in its commits, and git is how review reads them.
Review keeps a clone of its own for each repository, fetches the head of a pull request into it once, and reads the diff there.
It asks through a contract of its own, and an adapter fills it.

No worktree is read for a diff, and no clone I work in is written to.
The fleet is not asked: a machine does not drive git for its sessions, and the session picker's checks of a worktree stay what they are.

### The fleet is declared, and each machine makes it true

Later, what runs where is declared once for the fleet: machines, sessions and factories, each a resource with what I want and what is.
Every daemon reconciles what is placed on its own machine: a clone, a worktree, a tmux session.
It is [sketched](../architecture/fleet.md#the-declared-fleet-a-sketch), and not designed in full.

A session started by hand works as it does, and review is not changed by any of this: a pull request is the same wherever its session runs.

### The repository is the shared kernel

A worktree on a devbox and a pull request on a forge are about the same thing when they name the same repository and the same branch.
The repository is therefore an identifier of its own: `github.com/cruxy-eu/komrade`, and never a path.
The fleet says it for every worktree, and review says it for every pull request.
A change to how a repository is named affects both, so it changes deliberately and rarely.

### Every forge sits behind its own adapter

Review speaks in changes, pull requests and content, in words that are the same for every [forge](../domains/changes.md#forges).
An adapter translates for one kind of forge: it asks the forge, reads what it answers and hands review its own types.
No type of review names a forge, a key of its API or an HTTP status.

| Forge | Adapter | Reaches the forge through |
|---|---|---|
| GitHub | `komrade_review_github` | `komrade-github`, the one crate where GitHub lives. No adapter runs `gh` or calls GitHub itself. |
| Forgejo, later | `komrade_review_forgejo` | Forgejo's API. |

An adapter fills two contracts of review for its forge: the [feed](../domains/changes.md#the-feed) of pull requests, and the content of one pull request.
The feed is a stream, and how an adapter fills it is its own matter.
GitHub cannot tell komrade anything without a webhook, so GitHub's adapter asks, when someone looks, and never by the clock.
A Forgejo at home tells its adapter, with webhooks.
Swapping one way for the other changes nothing in review, the control plane or the app.

A repository's forge is the host in its name, so review routes by host and never by kind.
Adding a forge is adding an adapter and naming it where the daemon is built.

### A forge is a source, and review does not depend on it

A forge tells review that a pull request exists, with its title, its state, its checks and its description.
Review adds that to what it knows from git.

Without a forge, or with the forge down, the inbox, the diffs, the stacks, the marks and the reviews all work.
What the forge said last is kept, and shown as old.
The one thing review ever asks a forge to do is to merge a pull request, and nothing else waits for that.

### komrade is where reviews live

What I say about a change is komrade's own: comments, threads, verdicts.
No review is posted to a forge, and no adapter of a forge has a way to take one.
Agents act on komrade's reviews, and so will the factory.

Reviews are kept in the [workspace](../domains/reviewing.md#the-workspace) of the daemon I review on: the one the app talks to.

### One context defines every store

A feature keeps things through contracts of its own: review has one for its marks, one for what forges said, one for its reviews.
The [workspace context](../architecture/crates.md#the-workspace-context) names the stores of every feature in one place.
The composition root picks what is behind them: SQLite in a daemon, memory in a test.

A feature sees its own stores through the context, and no other feature's.
The factory's issues will be stores of the same workspace.

### The control plane carries, and knows nothing

The control plane moves an operation to a feature and the feature's answer back, and it sends the feature's live state to whoever follows it.
It does not know what a pull request is.
A feature brings its own operations, its own errors and its own state, and the control plane treats them all the same.

Review is the first feature.
The fleet becomes the second, when the fleet view is [served on the control plane](../architecture/control-plane.md#sessions-later).

### The daemon mounts, and decides nothing

The daemon's own job is the fleet.
For review, its composition root does two things: it builds review from its parts, and it mounts review on the control plane.
Later it routes the fleet's events to review, which is the one place where the two districts meet.
No review logic lives in the daemon, and no fleet logic lives in review.

### HQ holds no domain state

The app sends operations and follows live streams.
What it holds itself is what I look at: the selected pull request, the open panels, a search, my settings.
It decides nothing about a pull request: whether one is unread, where it sits in its stack and what is new in its diff all come from review.

### Features do not call each other

Review and the fleet never send each other an operation, and neither names the other's crates.

- What a feature tells without being asked is an [event](../architecture/events.md): which session works on which branch, a change that moved, a review that was finished.
  The daemon is the composition root, and it routes each event to the inputs of the features that react to it.
- What a feature needs from outside is a contract of its own that an adapter fills: review's clones, a forge's feed.
- What I do with one key may need two features, and then the app sends two operations: it asks review for my review as text, and asks the fleet to send it to a session.

### The factories build on the others, and none builds on them

[Factories](../domains/factory.md) come later.
There can be several, and each touches the other districts in the same four places:

| A factory | Through |
|---|---|
| Starts sessions | The fleet, as anyone starts a session. A session does not know that an issue started it, beyond an owner key it does not read. |
| Hears what I decided about its changes | Review's [verdict events](../architecture/events.md#verdicts). The daemon hands a verdict to the factory that owns the change, on its own machine or on another. |
| Keeps its issues and counters | Stores of the [workspace context](../architecture/crates.md#the-workspace-context), in the workspace of the daemon of its machine. |
| Runs on the machine it names | A factory is [declared for the fleet](../architecture/fleet.md#the-declared-fleet-a-sketch), with its machine, and its sessions run there. Several factories can name one machine, or each its own. |

- **Reviews work without a factory.**
  Review lists, shows and takes reviews of every change, whoever started its session.
  It names nothing of a factory: no factory, no issue, no workflow, no agent.
- **A change belongs to one factory at most.**
  It does so through its issue, and the changes of my own sessions belong to none.
- **A factory owns the link from its issues to their changes.**
  It started the sessions, and declares each with the issue that owns it.
  A verdict names a change, and reaches the factory that owns it, or nobody.
- **My reviews stay where I wrote them.**
  They are kept by the daemon I review on, whichever factory owns the change, and a factory is handed the verdict with the review.
- **Nothing in the three milestones depends on them.**

### The control plane stays on one machine

A daemon serves the control plane to the clients of its own machine, and the desktop app is the first.
Daemons talk to each other over the [mesh](../domains/fleet.md#mesh), in the words of `komrade-protocol`.
The two never mix: no client speaks to a daemon over the mesh, and no daemon sends another one an operation.

## Boundaries that matter

- **A change is not a pull request.**
  A change is the work on a branch, and git knows it.
  A pull request is what a forge knows about a change, when a forge knows it.
- **A review is not the factory's.**
  It is quality control for the factory, and it is there without one.
  A review is about a change and never about an issue.
- **A change is not a session.**
  A change exists without any session, and a session exists before it has a pull request.
  They are the same work when they name the same repository and branch.
- **A stack is not a list.**
  A stack is a tree: two changes can build on the same one.
- **A project is not a repository.**
  A project is a set of directories on one machine, under a name I chose.
  A repository is the same on every machine.
  The inbox groups by repository, and shows the name of the project where it has one.
- **A forge is not GitHub.**
  Review's words name no forge, and what only GitHub does stays in GitHub's adapter.
- **A forge is not needed.**
  It adds, and its absence takes nothing away.
- **A review is not a forge's.**
  komrade keeps it, and what a forge calls a review is part of what the forge knows.
- **Unread is not unseen.**
  A change is read when I saw where it stands.
  It is seen up to the state I last looked through.
  The first decides the dot in the inbox, and the second decides what the diff shows as new.
- **An event is not a request.**
  An event says what happened, to whoever the daemon routes it to.
  A contract asks for something and gets an answer.
- **The bus is not the live stream.**
  The bus is between features, inside a daemon.
  The live stream is from a feature to its clients.
- **The feed is not the cache.**
  A feed brings pull requests, and review keeps them, also on disk.
  A feed that asks and a feed that is told fill the same state.
- **The overview's pull request is not review's.**
  The session picker shows the pull request of a worktree from the daemon's overview, which asks `komrade-github` for that worktree.
  Review asks a forge on its own, for the pull requests that concern me.
  The two live side by side, and neither reads the other.
- **The inbox is not a notification list.**
  It is computed from the pull requests that concern me, and a forge's notifications play no part.
- **The app is not the only client.**
  Everything the app can do is an operation, so the CLI and a test can do it too.
