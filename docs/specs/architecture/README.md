# Target architecture

komrade HQ is built from three kinds of parts.

- **HQ**, the desktop app, is a window.
  It shows review and takes my keys.
- A **feature** holds logic behind the control plane.
  Review is the first one.
- The **daemon** runs on every machine.
  It manages the fleet of sessions, hosts the control plane, mounts the features and routes their events.

The app talks to one daemon, the one of its own machine, which these documents call its **home**.

| Document | What it covers |
|---|---|
| [Sessions, machines and the mesh](fleet.md) | The daemon, sessions in tmux, the overview, iroh, trust and pairing, and what the fleet still has to build. |
| [The declared fleet](fleet-model.md) | The fleet as it is meant to work: resources I declare once, where that declared state lives, how each daemon reconciles, placement, and tmux as the runtime. |
| [Control plane](control-plane.md) | The API between a daemon and its clients: operations, live streams, revisions, and what review says over it. |
| [Events](events.md) | How features tell each other what happened, and how the composition root wires them. |
| [Identity](identity.md) | Every entity per district and what identifies it, and what is definition, kept state and live state. |
| [Crate layout](crates.md) | The crates of the workspace, what each one holds, which ones are sans-IO, and how the IO edge drives them. |

The [interactive diagram](diagram.html) shows one change on its way to the screen, where each part runs in a fleet, and every crate with its dependencies.
Open the file in a browser.

## Components

```mermaid
flowchart LR
  GH(["GitHub"])
  FJ(["Forgejo, later"])

  subgraph daemon["Home daemon"]
    GIT["Git's side<br/>the checkouts of this machine"] -->|states · diffs| RV
    KG["komrade-github"] --> AG["GitHub's adapter<br/>feed · content"]
    AF["Forgejo's adapter<br/>feed · content"]
    AG -.->|pull requests, when it can be asked| RV
    AF -.-> RV
    RV["Review<br/>state machine<br/>changes · stacks · inbox · marks · reviews"]
    FLEET["Fleet<br/>sessions · worktrees"] -->|events| BUS(["Event bus"])
    BUS -->|routed by the daemon| RV
    RV -->|events| BUS
    RV <-->|operations · changes| CP["Control plane<br/>HTTP + WebSocket<br/>on the daemon's socket"]
    RV <--> FILES[("Workspace<br/>marks · what forges last said · reviews<br/>SQLite")]
  end

  GH --> KG
  FJ -.-> AF
  CP <-->|operations · live stream| CLIENT

  subgraph app["HQ, the desktop app"]
    CLIENT["Review client"] --> STATE["App state<br/>selection · panels · palette"]
    STATE --> UI["gpui<br/>windows · keys"]
    UI -->|commands| STATE
  end

  FLEET <-.->|the declared state and its status, later| other
```

| Component | Responsibility |
|---|---|
| **Review** | Hold the changes of my checkouts, build the stacks, compute the inbox, keep the marks, keep the content of opened changes, and work out what is new in a diff. Later, hold my reviews. It is a state machine: it does no IO and never waits. |
| **Git's side** | Read what a checkout holds against its base, from the checkout, through git: a state of each, and the diff of the one I open. It is review's first source, and it needs nothing outside the machine. |
| **A forge's adapter** | Speak to one kind of [forge](../domains/changes.md#forges) for review: bring the open pull requests of each watched repository there, and the content of one pull request. It adds to what git knows, and review works when it is silent. GitHub's reaches GitHub through `komrade-github` alone. |
| **Fleet** | Know the sessions and worktrees of every machine of the fleet, and say so as events. |
| **Event bus** | Carry what a feature says happened to the daemon's routing, which turns it into inputs of other features. In memory. See [events](events.md). |
| **Workspace** | Keep what must outlive the process: the marks, what each forge last said, and my reviews. One context defines its stores, and SQLite is behind them for now. |
| **Control plane** | Carry operations to a feature and its live state to whoever follows it. Count the followers of each feature. |
| **Review client** | Send review's operations and follow its live stream, typed. |
| **App state** | Hold what I look at. Turn commands and messages into what the window shows and which operations to send. It does no IO either. |
| **gpui** | Draw the window, read the keys, and run the tasks that wait on the client. |

## Principles

- **Logic decides, and the edge waits.**
  Review and the state of the app are state machines.
  They do no IO, and they never wait.
  The edge is async: it owns the sockets, the processes, the timers and the tasks, and it calls a state machine with what happened.
  See [the crate layout](crates.md#review-is-a-state-machine).
- **Git first, a forge second.**
  What my sessions changed is in their worktrees, and review reads it there.
  A forge adds what it knows when it can be asked, and nothing waits for it.
- **komrade owns reviews.**
  What I say about a change is kept by komrade and never posted to a forge.
  Agents act on what komrade holds.
- **It works without the internet.**
  The inbox, the diffs, the stacks, the marks and the reviews need the machines of my fleet and the network between them, and no more.
  See [without the internet](#without-the-internet).
- **Features react through events.**
  A feature says what happened, and the daemon routes that to whoever reacts.
  No feature names another.
  See [events](events.md).
- **One task owns review.**
  A single task in the daemon holds the state machine and feeds it one input at a time: a state from git, a delivery, an event, an operation, content that arrived.
  Nothing locks, and every change has one order.
- **Slow work never holds review up.**
  Git in a large worktree takes a moment, and asking a forge takes seconds.
  The edge runs both elsewhere and hands the result to review as an input.
  An operation that needs content that is not there yet is answered when the content arrives, and the operations behind it do not wait for it.
- **A follower gets states.**
  Review tells the control plane what a repository's part of the inbox is now, under a revision.
  A client that applies every message holds what review holds.
- **Nothing asks a forge while nobody looks.**
  The control plane counts the followers of review's stream.
  Review tells each feed to work while there is one.
  That is review's own signal: the idle timer of the session overview plays no part.
- **A diff is a diff.**
  It comes from git for a change with a checkout, and from a forge for one without.
  Both reach review as patches, and nothing after that point knows which it was: not the diff crate, not the API, not the app.
- **Review names no forge.**
  Its words are the same for GitHub and for Forgejo, and it routes each repository to the forge of its host.
  What only one forge does stays in that forge's adapter.
- **The app is one client.**
  Everything it does is an operation, so the CLI and a test can do it too.

## The daemon hosts

The daemon's own job is the fleet of sessions.
For everything else it is a host: it mounts features, routes their events, and decides nothing for them.

```mermaid
flowchart TB
  BIN["komrade daemon<br/>the binary"] -->|builds| PARTS["git's side · the adapter of each forge · the workspace context · the event bus · review's configuration"]
  BIN -->|builds| FP["machine client · session registry · mesh"]
  subgraph D["komrade-daemon: the composition root"]
    A["puts its checkouts on the bus"]
    R["routes every event to the inputs it becomes"]
    M["mounts review on the control plane"]
    S["serves the control plane on the daemon's socket"]
  end
  PARTS -->|handed in| D
  FP -->|handed in| D
```

- **The binary builds the parts.**
  `komrade daemon` names the concrete ones: git's side, the adapter of each forge this machine has, GitHub's always and one for each host of `[review.forges]`, the workspace context over SQLite, and the bus in memory.
  `komrade-dev` builds others, all from `komrade_review_memory`: changes and pull requests from a list, and no file.
  Adding a forge is one line there, and leaving every forge out is none.
- **The daemon assembles them.**
  It mounts review on the control plane, and routes the events of the fleet to review.
  It builds nothing itself, and holds no logic of review.
- **The daemon routes events with one `match`.**
  Every event of every feature has an arm that says which inputs it becomes.
  See [who wires them](events.md#who-wires-them).
- **Finding the checkouts changes nothing else.**
  While someone follows review, the daemon looks at its worktrees and sessions at `review.checkout_interval`, and reads the remote of each clone once.
  It does not wake the [overview](fleet.md#worktrees-projects-and-the-overview): what the session picker reads, and when the overview asks GitHub, stay as they are.
- **Every daemon mounts review.**
  It costs nothing where nobody follows it: a daemon on a headless devbox never asks a forge, and needs no login to one.

## One change, end to end

An agent commits twice in the worktree of a session, and has pushed nothing.

```mermaid
sequenceDiagram
  participant T as The worktree
  participant G as Git's side
  participant R as Review
  participant B as Event bus
  participant C as Control plane
  participant A as App state
  participant W as Window

  G->>T: what does the branch hold now
  T-->>G: a new head, two commits ahead
  G->>R: LocalChangesChanged(checkout, state)
  Note over R: The head moved.<br/>The read mark names the old one: unread.
  R->>B: ChangeMoved(change, head)
  R->>C: Publish(repository changed, revision 42)
  C->>A: change, revision 42
  Note over A: The selection stays on the change.
  A->>W: the row gets its dot, and 2 unpushed
  A->>C: get-content
  C->>R: the operation
  R->>G: ReadDiff(checkout)
  G->>T: the diff against the merge base
  T-->>G: patches
  G->>R: ContentArrived
  Note over R: Compared with the diff of the seen mark.
  R-->>C: the answer: content, with what is new
  C-->>A: the answer
  A->>W: the diff, new lines with a yellow edge
```

No forge took part, and none was needed.
When the agent pushes and a pull request exists, GitHub's adapter brings its number, its title and its checks with its next delivery, and the same row gains them.

## Without the internet

komrade is used on my own network and my own fleet, and has to work when the internet does not.

| It still works | From |
|---|---|
| The inbox of my sessions and worktrees, with their stacks | The checkouts, and git. |
| Every diff of a change with a checkout, and what is new since my last look | Git, and the diff review kept. |
| Read, unread, seen and viewed | Review's own files. |
| Reviews: writing them, reading them, handing one to a session | The workspace. |
| Sessions on other machines of mine, and their diffs | The mesh, on the home network: its relay runs there already. See [the mesh without the internet](fleet.md#without-the-internet). |
| Pull requests of a Forgejo in the homelab | The home network. |
| What a forge on the internet last said: numbers, titles, checks, descriptions | Review's own files, shown as old. |

| It needs the internet | Why |
|---|---|
| Anything new from GitHub: a new pull request, a check that finished, a description that changed | GitHub is on the internet. |
| The diff of a pull request that no checkout of mine has, when review never fetched it | Only GitHub has that branch. |
| Merging a pull request on GitHub, and `git push` or `git fetch` to it | The same. |
| Reaching a machine of mine that is not on the home network | It is somewhere else. |

That is the whole list.
Nothing in it stops me from seeing what my sessions changed, or from reviewing it.

## The fleet

Sessions will run on several machines.
The design holds for that because of where each fact lives.

| Fact | Lives | Known by |
|---|---|---|
| What a session changed: commits, unpushed and uncommitted work | In the worktree, on its machine | The daemon of that machine, through git |
| A worktree and the branch it has checked out | On its machine | The daemon of that machine |
| Whether a session is alive | On its machine | The daemon of that machine |
| A pull request, its checks, its description | On its forge | Review, through the adapter of that forge, and from what it kept |
| My reviews: comments, threads, verdicts | In the workspace of the daemon I review on | Review, in the home daemon |
| What I read and saw | In the same workspace | The same |
| What I look at | In the app | The app |

```mermaid
flowchart LR
  subgraph laptop["laptop: where I sit"]
    APP["HQ"]
    subgraph HD["Home daemon"]
      RV["Review"]
      FV["Fleet view"]
      ST[("Workspace")]
      FV -->|checkouts, as events| RV
      RV <--> ST
    end
    LS["Sessions and worktrees<br/>of the laptop"] --> FV
    APP <-->|control plane| RV
  end

  subgraph devbox["devbox"]
    DD["Daemon"] --- DS["Sessions and worktrees<br/>of the devbox"]
  end

  DD -->|mesh: the status of what it runs, the diff of a worktree| FV
  RV -.->|the adapter of each forge, when it answers| GH["GitHub · Forgejo"]
  DS -->|git push| GH
```

- **Review is followed where I sit.**
  The app follows the review of its home daemon, and that daemon asks the forges.
  Asking a forge from every machine would ask the same question several times.
- **A session on another machine reaches review as a checkout.**
  The devbox says what it runs, as the status of [the declared fleet](fleet-model.md): its worktrees, each with its repository and its branch.
  The fleet view turns them into checkouts.
- **What runs where is declared, later.**
  I declare a session on a machine or anywhere, and a factory with its machine, once for the whole fleet.
  Every daemon keeps that, and makes true what is placed on its own machine, in tmux.
- **A change is read where its worktree is.**
  Only that machine can run git in the worktree.
  Its daemon says what git knows of each change with the status of its sessions, and answers a request for the diff of one, over the mesh.
  The home daemon hands both to review through the same contract that git fills for its own machine, so review cannot tell the two apart.
  The first version reads the checkouts of the home machine alone: a checkout elsewhere gets its diff in [a later step](../plan.md#22-changes-on-other-machines).
- **A daemon has one workspace.**
  My reviews and my marks are kept by the daemon the app talks to, in its [workspace](../domains/reviewing.md#the-workspace).
  A daemon that hosts a [factory](../domains/factory.md), later, keeps that factory's issues in its own.
  Nothing copies a workspace between daemons: see [reviews in a fleet](../domains/reviewing.md#reviews-in-a-fleet).
  An agent on the devbox hears of a review when I hand it to its session.
- **Only what the fleet shares crosses the mesh.**
  Daemons exchange the declared state with its status, and diffs of worktrees, in `komrade-protocol`.
  Later, a finished review is handed to the machine of the factory that owns its change: see [verdicts on another machine](events.md#verdicts-on-another-machine).
  No operation and no pull request travels between machines.
- **The app never talks to another machine.**
  Its home reaches the fleet for it.
- **Review does not change when the fleet arrives.**
  With one machine, the checkouts come from that machine.
  With more, more checkouts arrive the same way.

Actions on a session of another machine, such as opening it or sending it my review, go to the fleet, not to review.
They wait for the fleet's own work: see [the plan](../plan.md#21-the-fleet-in-the-inbox).

## What is kept

| What | Where | Lost on a restart |
|---|---|---|
| The changes, their stacks, the inbox | The memory of review | Yes, and read again from git at once. |
| What each forge last said: summaries, and the content of opened pull requests | The same | No. It is shown as old until the forge answers again. |
| Marks, and the diffs of the seen marks | The workspace: `workspace.db` in the data directory | No. |
| My reviews, with their threads and the diffs they were made on | The same | No. |
| The declared state of the fleet, later | The workspace of every daemon | No. A daemon that was off catches up with the others. |
| Settings of the app | `hq.toml` in the configuration directory | No. |
| Recently opened | A file of the app in the data directory | No. |

The workspace is one SQLite database for now, behind [a context that defines its stores](crates.md#the-workspace-context).
Every location comes from `komrade-dirs`: a binary resolves the directories once, and hands each part the path it needs.

## Configuration

Review reads its settings from `[review]` in the global configuration, `~/.config/komrade/config.toml`, and from no repository's `.komrade.toml`.
The binary reads the file, and hands each part its own configuration.

| Setting | Meaning | Default |
|---|---|---|
| `review.checkout_interval` | The time between two looks at the worktrees and sessions, while someone follows review. | 5 seconds |
| `review.local_change_interval` | The time between two looks at what git knows of the checkouts, while someone follows review. | 10 seconds |
| `review.poll_interval` | The time between two questions to GitHub about the same repository. | 60 seconds |
| `review.pull_request_limit` | The most open pull requests read of one repository. | 200 |
| `review.fetch_ahead` | How many unread changes have their content fetched before I open them. | 10 |
| `review.keep_marks` | How long the marks and the reviews of a change are kept once its branch has no checkout and no open pull request. | 30 days |
| `review.forges."<host>"` | A forge other than `github.com`, by the host of its remotes: its kind, and its token. In the global configuration alone. | None. `github.com` is built in and has no entry. |

Nothing tunable is a constant in the code: an interval, a limit or a size that someone may want to change is a setting with a name and a default.

## Processes

| Command | Starts | Use |
|---|---|---|
| `komrade daemon` | The daemon, with review mounted over git and the forges of the machine | Every day. |
| `komrade-dev` | The same daemon over seeded sessions and seeded changes | Working on the app without a worktree or a forge. |
| `komrade_hq` | The desktop app, which connects to the daemon's socket | Every day. |
| `komrade_hq --fixtures` | The desktop app over data of its own, with no daemon | Working on how the app looks. |

## What became of `docs/architecture.md`

`docs/architecture.md` described the target of the whole of komrade: a machine layer, a factory layer, a web console, and iroh between all of them.
It is gone, and these specs hold what is still valid of it.
One tree of documents cannot contradict itself the way two did.

| It held | Now |
|---|---|
| The daemon, tmux sessions, the Unix socket and the loopback port | [Sessions, machines and the mesh](fleet.md), as built. |
| iroh, trust and pairing, `machines.toml` | [Sessions, machines and the mesh](fleet.md#transport-iroh), as built. |
| The machine protocol, attach from anywhere, mirrors, code between machines | [What is still to build](fleet.md#what-is-still-to-build), as target. |
| The workspace layout and the naming rules | [Crate layout](crates.md). |
| The console: a Dioxus app in WebAssembly, served by a daemon, paired as a browser over iroh on `komrade/api/1` | Dropped. The UI is the native desktop app, which reaches the daemon of its own machine over its Unix socket. |
| A `-spec`, a `-server` and a `-client` crate per protocol, with an irpc enum, and a postcard-compatible `komrade-api-spec` | The API between a daemon and its clients is the [control plane](control-plane.md): operations as types, JSON alone, one group of `api`, `server` and `client` per feature. What daemons say to each other is `komrade-protocol`. |
| Changes over SSE | A feature has a live stream over a WebSocket. Today's `GET /api/events` stays as it is. |
| The factory layer: boards, the orchestrator and its reconcile loop, placement, seats, how agents report back, switching factories | Out of this design: see [the agent software factory](../README.md#future-the-agent-software-factory). The text is in the history of the repository, in `docs/architecture.md` at commit `771c694`. |
| A build order of ten steps | The fleet's part is [what is still to build](fleet.md#what-is-still-to-build). komrade HQ has [its own plan](../plan.md). |
