# Town plan

The town plan splits komrade into districts.
Each district owns a set of concepts and a clear responsibility.
Districts talk to each other through narrow, named contracts, and tell each other what happened through events that the host routes.

## Map

```mermaid
flowchart TB
  subgraph clients["Clients"]
    HQ["HQ<br/>sidebar · terminals · changes · mail · board · Komrades · journal · fleet"]
    PK["The picker · the CLI · the menu bar item"]
  end

  subgraph core["Core"]
    WS["Workspaces<br/>factory · project · workspace · worktree · address"]
    SE["Sessions<br/>session · agent · status · terminal"]
    WT["Walkie Talkie<br/>message · mailbox · safehouse"]
    OR["Orchestration<br/>mission · task · dispatch · gate · board"]
    KO["Komrades<br/>persona · triggers · waking"]
    RV["Review<br/>change · stack · inbox · marks · reviews"]
  end

  subgraph support["Supporting"]
    FL["Fleet<br/>machine · mesh · trust list · fleet directory · hub · placement"]
    JO["Journal<br/>entry · actor · kind"]
  end

  subgraph generic["Generic"]
    CP["Control plane<br/>features · operations · live streams · who asks"]
    HO["Host<br/>composition root · event routing · roles"]
    AR[("Archive<br/>the stores · SQLite")]
  end

  subgraph outside["Outside"]
    TM(["tmux"])
    GT(["git"])
    AG(["Agent CLIs<br/>Claude Code"])
    FG(["Forges<br/>GitHub · Forgejo"])
    TR(["Trackers<br/>Linear · GitHub Issues"])
  end

  KE["Shared kernel<br/>Repository · MachineName · the names · Address"]

  HQ -->|operations| CP
  PK -->|operations| CP
  CP -->|live streams| HQ
  CP -->|carries| core
  CP -->|carries| support
  HO -->|mounts, and routes the events of| core
  HO -->|routes every event to| JO
  WS -->|rows of the inbox, an event| RV
  SE -->|the sessions of a machine, an event| RV
  WS -->|a workspace wants a first session, an event| SE
  SE -->|a session stopped, an event| OR
  RV -->|verdicts, an event| OR
  OR -->|a task is ready, an event| KO
  OR -->|a child workspace, an event| WS
  WT -->|mail arrived, an event| KO
  FL -->|which machines answer, an event| WS
  SE --> TM
  SE --> AG
  WS --> GT
  RV --> GT
  RV -.-> FG
  OR -.-> TR
  core --> AR
  FL --> AR
  core --- KE
  support --- KE
```

An arrow between two districts is an event that the host routes: the district at its tail never names the one at its head.

## Districts

| District | Type | Owns | Responsibility |
|---|---|---|---|
| [Workspaces](../domains/workspaces.md) | Core | Factory, Project, Repository, Workspace, Worktree, [Address](../architecture/addresses.md) | Holds what each project's workspaces should be, and makes it true on the machine each is placed on: a directory, and a worktree of each repository. Tells, as events, which workspaces exist with their branches, and that a workspace wants a first session or goes. |
| [Sessions](../domains/sessions.md) | Core | Session, Free session, Lobby, Agent, Status, Terminal | Runs the sessions of a machine in tmux, in a workspace, in the home of a Komrade or in a plain directory, starts the agents in them, and serves the terminal of each. Says what each agent is doing, from its hooks. Tells, as events, the sessions of its machine, a session that started or ended, and a status that changed. Hears that a workspace wants a first session, or goes. |
| [Walkie Talkie](../domains/walkie-talkie.md) | Core | Message, Mailbox, Safehouse | Carries mail between addresses. Keeps it first, delivers it when its recipient can take it, and hands it to another machine until it has arrived. |
| [Orchestration](../domains/orchestration.md) | Core | Mission, Task, Dispatch, Gate, Board | Holds the work of a factory as tasks that depend on each other, hands each to a worker, notices a worker that stopped, and shows it all as a board. Does nothing until someone uses it. |
| [Komrades](../domains/komrades.md) | Core | Komrade, Trigger, Wake | Keeps the personas that persist, and decides when each wakes and with what. |
| [Review](../domains/changes.md) | Core | Change, Stack, Pull request, Inbox, Feed, [Mark, Content, Diff, Thread, Review](../domains/reviewing.md) | Knows what each workspace changed, how changes stack, what I read and saw, and what is new since. Holds what I wrote about them: komrade is where reviews live. Builds the inbox from the rows that workspaces and sessions state and the pull requests that forges know, and works out the roll-up of each workspace. |
| [HQ](../domains/hq.md) | Core | Selection, Panel, Pane, Place, Command palette, Keymap, Setting | Shows every feature and takes my keys. It holds what I look at, and nothing that a feature does not tell it. |
| [Fleet](../domains/fleet.md) | Supporting | Machine, Mesh, Trust list, Fleet directory, Hub, Placement | Joins my machines, says which machine is the hub of which factory and the home of which Komrade, and picks the machine for a workspace. |
| [Journal](../domains/journal.md) | Supporting | Entry, Actor, Kind | Keeps what happened, numbered, with who did it. |
| [Control plane](../architecture/control-plane.md) | Generic | Feature, Operation, Answer, Live stream, Subject, Revision, Run, Follower, who asks | Carries operations and live state between a daemon and its clients, and between two daemons, the same way for every feature. |
| [Host](../architecture/README.md#the-host) | Generic | Composition root, Mount, Role, [Event routing](../architecture/events.md), Service, Health | Runs on every machine, builds each feature from its parts, mounts it in the roles this machine has, and routes the events of one feature to another. |
| [Archive](../domains/reviewing.md#the-archive) | Generic | Store, Archive context | Keeps what a daemon must not lose. One context defines every store, and what is behind a store can be swapped. |
| Forges and trackers | Generic | Forge, Tracker, the adapter of each | Are where pull requests and issues live. Optional sources: each adds what it knows, behind its own adapter, and komrade works without any. |

The core districts are what this design is for.
The supporting districts serve them.
The generic districts solve problems that are not specific to working with agents.

The **shared kernel** is no district.
It holds the identifiers that more than one district names: the [`Repository`](../domains/workspaces.md#repository), the `MachineName`, the names of a factory, a project, a workspace, a session and a Komrade, and the [`Address`](../architecture/addresses.md) built from them.

## Relationships

### The workspace is what everything hangs on

A session usually lives in a workspace, and names it.
A change belongs to a workspace by its repository and its branch.
A dispatch gets a workspace of its own.
An address is built on one.
So the workspace is the one concept that every core district meets, and each meets it by its name alone: `komrade/fix-inbox`.

No district reads the workspace of another through a call.
Workspaces state what exists as events, and the host routes them.

### A factory's hub is the one writer of its state

The workspaces of a factory's projects, its mail, its missions and its reviews are kept on one machine, its [hub](../domains/fleet.md#hub).
Every district that keeps something for a factory keeps it there, in the archive of that daemon.
A machine that only runs work keeps nothing: tmux, git and the file system are its truth, and it reports them.

So a district is the same code in every daemon, mounted in the roles that the [fleet directory](../domains/fleet.md#the-fleet-directory) gives the machine: as the hub of some factories, as the machine for what is placed on it, as the home of some Komrades.

### Review is downstream of the workspaces

The inbox of review is generic: groups of rows, which a source states.
The feature `workspaces` is one source: it states a row for every workspace, with its branches attached.
The feature `sessions` is the other: it states the sessions of each machine, each with its place, its agent and its status.
The inbox lists each session under the row of its workspace, and works out the roll-up of that workspace from their statuses.
Review joins a row to a pull request by the branch that is attached to it, and hangs the stack under it.
Review knows no session and no tmux: it knows a row, and what is attached to it.

### Review is downstream of the forges, and does not depend on them

A forge tells review which pull requests concern me, through the [feed](../domains/changes.md#the-feed) that its adapter fills.
A pull request makes a change known: it is attached to the rows that name its repository and its branch, listed in the stacks under them, and has an item of its own when no checkout has its branch.
What a pull request changes is in its commits, and review reads them through git, in [clones of its own](../domains/changes.md#reviews-own-clone).
Without a forge, or with the forge down, the inbox, the diffs, the stacks, the marks and the reviews all work.

### komrade is where reviews live

What I say about a change is komrade's own: comments, threads, verdicts.
No review is posted to a forge, and no adapter of a forge has a way to take one.
A review reaches the agent that wrote the code as mail, and its verdict reaches orchestration as an event.

### Orchestration uses workspaces and mail, and names neither

A dispatch needs a workspace with a worker in it, and a brief that reaches the worker.
Orchestration says so as events: "this dispatch needs a workspace", "this brief goes to this address".
The host routes the first to workspaces and the second to the Walkie Talkie.
What comes back is routed the same way: a session stopped, a worker reported, a verdict was given.

So orchestration is tested with plain calls: a task, an input, and the outputs it returns.

### A Komrade is a client, not a part

A Komrade is an agent in a session.
What it does, it does as any agent does: through the CLI, with its own address.
The district Komrades decides only when one wakes and with what brief.
It holds no logic of orchestration and none of mail: a Komrade that works a board reads tasks and starts dispatches with the same operations as I do.

### The fleet places, and knows nothing of what it places

The fleet knows machines: which answer, their labels, how much room each has.
[Placement](../domains/fleet.md#placement) answers one question: which machine, for something that asks for anywhere, a name or a label.
It does not know what a workspace is.

### The journal hears everything, and tells nothing back

Every event of every district passes the routing of the host, which says which entry it becomes, or that it becomes none.
The journal changes no other district.
A Komrade's trigger is a filter on what the journal records, which the district Komrades holds.

### The control plane carries, and knows nothing

The control plane moves an operation to a feature and the feature's answer back, and it sends the feature's live state to whoever follows it.
It does not know what a workspace or a pull request is.
A feature brings its own operations, its own errors and its own state, and the control plane treats them all the same.

Proposed: it is spoken on two transports, the Unix socket for the clients of a machine and the mesh between daemons.
See [open questions](../open-questions.md#the-control-plane-over-the-mesh).
Today a daemon mounts two features on the Unix socket: review, and [`sessions`](../architecture/control-plane.md#sessions), which opens a session in my terminal.
`sessions` grows into a feature of the target, next to `workspaces`.

### The host mounts, and decides nothing

The host builds each feature from its parts and mounts it on the control plane.
It holds the one function that routes events, an exhaustive `match`.
No logic of a feature lives in the host.

### Clients hold no domain state

HQ, the picker and the CLI send operations and follow live streams.
What a client holds itself is what I look at: the selected workspace, the open panes, a search, my settings.
It decides nothing: whether a workspace needs me, where a change sits in its stack and whether a task is ready all come from a feature.

### Features do not call each other

No feature sends another an operation, and none names another's crates.

- What a feature tells without being asked is an [event](../architecture/events.md).
  The host routes each event to the inputs of the features that react to it.
- What a feature needs from outside is a contract of its own that an adapter fills: review's clones, a forge's feed, the terminal runtime of sessions.
- What I do with one key may need two features, and then the client sends two operations.
  `komrade hook` does so too: it tells sessions what an agent is doing, and asks the Walkie Talkie what mail waits for it.

### Every outside thing sits behind its own adapter

| Outside | Adapter | For |
|---|---|---|
| tmux | `komrade_machine`, over `komrade_pty` and `komrade_tmux`, behind the contract `Terminals` of `komrade_session`, and `komrade_tmux` itself behind its contract `Seat` | Sessions |
| git | `komrade_workspaces_git` and `komrade_review_git`, over `komrade_git` | Worktrees, and review's clones |
| An agent CLI | `komrade_agents`, as data | Starting an agent, and what its hooks mean |
| GitHub | `komrade_review_github`, over `komrade_github` | Pull requests |
| A Forgejo, later | `komrade_review_forgejo` | Pull requests |
| A tracker, later | `komrade_orchestration_linear`, `komrade_orchestration_github` | Issues as tasks |
| iroh | `komrade_mesh` | The mesh |
| SQLite | `komrade_archive_sqlite` | The stores |
| Files | `komrade_session_files` | The records of sessions of before the archive |

No type of a core district names what is behind an adapter.

## Boundaries that matter

- **A workspace is not a worktree.**
  A worktree is git's: one checkout of one repository.
  A workspace is komrade's: one directory for one piece of work, with a worktree of each repository it touches.
- **A workspace is not a session.**
  A workspace exists with no session, a session ends while its workspace stays, and a session lives without a workspace.
- **A session is not an agent.**
  A session is a terminal.
  An agent is what may run in it.
- **A Komrade is not an agent definition.**
  It is one persona with one memory.
  A worker is an agent CLI, a model and a brief, and has no definition.
- **A factory is not a project.**
  It has projects, and the Komrades that work on all of them.
- **A project is not a repository, and a factory is not a machine.**
  A project has one or more repositories, and the state of its factory lives on one machine.
  Its work runs on any.
- **A task is not an issue.**
  A task is komrade's own, and may link to an issue of a tracker.
- **A dispatch is not a task.**
  A task is the work, and a dispatch is one attempt at it.
- **A change is not a pull request.**
  A change is the work on a branch, and git knows it.
  A pull request is what a forge knows about a change, when a forge knows it.
- **A change is not a workspace.**
  A workspace has a change for each branch of its stack, in each repository.
  A change exists without any workspace.
- **A stack is not a list.**
  A stack is a tree: two changes can build on the same one.
- **A review is not a forge's.**
  komrade keeps it, and what a forge calls a review is part of what the forge knows.
- **Unread is not unseen.**
  A change is read when I saw where it stands.
  It is seen up to the state I last looked through.
- **An event is not a request.**
  An event says what happened, to whoever the host routes it to.
  A contract asks for something and gets an answer.
- **An event is not a message.**
  An event is between features, inside one daemon.
  A message is mail between addresses, and it is kept.
- **The journal is not the state.**
  It records what happened.
  Nothing is rebuilt from it.
- **The bus is not the live stream.**
  The bus is between features, inside a daemon.
  The live stream is from a feature to its clients.
- **An address is not a place.**
  It names who, and never where.
- **HQ is not the only client.**
  Everything it does is an operation, so the picker, the CLI, an agent and a test can do it too.
