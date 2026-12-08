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
| [Sessions, machines and the mesh](fleet.md) | The daemon, sessions in tmux, the overview, iroh, trust and pairing, what the fleet still has to build, and a sketch of the fleet as declared state. |
| [Control plane](control-plane.md) | The API between a daemon and its clients: operations, live streams, revisions, and what review says over it. |
| [Events](events.md) | How features tell each other what happened, and how the composition root wires them. |
| [Where review gets its data](sources.md) | A generic inbox that sources fill, my sessions and worktrees as its rows, pull requests attached to them, every source as a stream, what runs while someone looks, where a diff is read, and what that changes in what is built. |
| [Identity](identity.md) | Every entity per district and what identifies it, and what is definition, kept state and live state. |
| [Crate layout](crates.md) | The crates of the workspace, what each one holds, which ones are sans-IO, and how the IO edge drives them. |

The [interactive diagram](diagram.html) shows one change on its way to the screen, where each part runs in a fleet, and every crate with its dependencies.
[The data-flow page](../review-data-flow.html) shows how the review screen gets its data, moment by moment: who asks, when, and which stream carries it.
[The page on changes and items](../changes-and-items.html) shows review and the inbox as two parts, the heads of a change, and every event of review with who listens.
Open the files in a browser.

## Components

```mermaid
flowchart LR
  GH(["GitHub"])
  FJ(["Forgejo, later"])

  subgraph daemon["Home daemon"]
    KG["komrade-github"] --> AG["GitHub's adapter<br/>feed · content<br/>asks when I look"]
    AF["Forgejo's adapter<br/>feed · content<br/>takes webhooks"]
    AG -->|my pull requests| RV
    AF -.-> RV
    GIT["Review's clones<br/>one bare clone for each repository"] -->|commits · diffs| RV
    RV["Review<br/>state machine<br/>changes · stacks · inbox · marks · reviews"]
    RV -->|events| BUS(["Event bus"])
    BUS -->|routed by the daemon| RV
    RV <-->|operations · the inbox · each open change| CP["Control plane<br/>HTTP + WebSocket<br/>on the daemon's socket"]
    RV <--> FILES[("Workspace<br/>marks · what forges last said · reviews<br/>SQLite")]
  end

  KG -.->|one GraphQL query, when I look| GH
  FJ -.->|webhooks| AF
  GIT -.->|git fetch, once for each head| GH
  CP <-->|operations · live streams| CLIENT

  subgraph app["HQ, the desktop app"]
    CLIENT["Review client"] --> STATE["App state<br/>selection · panels · palette"]
    STATE --> UI["gpui<br/>windows · keys"]
    UI -->|commands| STATE
  end
```

| Component | Responsibility |
|---|---|
| **Review** | Hold the pull requests that concern me, build the stacks, compute the inbox, keep the marks, hold the content of the changes someone has open, and work out what is new in a diff. Later, hold my reviews. It is a state machine: it does no IO and never waits. |
| **A forge's adapter** | Speak to one kind of [forge](../domains/changes.md#forges) for review: bring the open pull requests that concern me there, as a stream, and the forge's part of the content of one pull request. GitHub's asks GitHub when someone looks, through `komrade-github` alone, and has no timer. Forgejo's is told, by webhooks. |
| **Review's clones** | Keep one bare clone for each repository, fetch the head of a pull request into it once, and read its commits and its diff there, through git. Nothing of mine is read: no worktree and no clone I work in. |
| **Event bus** | Carry what a feature says happened to the daemon's routing, which turns it into inputs of other features. In memory. See [events](events.md). |
| **Workspace** | Keep what must outlive the process: the marks, what each forge last said, and my reviews. One context defines its stores, and SQLite is behind them for now. |
| **Control plane** | Carry operations to a feature and its live state to whoever follows it: the inbox, and each change that is open. Count the followers of each. |
| **Review client** | Send review's operations and follow its live streams, typed. |
| **App state** | Hold what I look at. Turn commands and messages into what the window shows and which operations to send. It does no IO either. |
| **gpui** | Draw the window, read the keys, and run the tasks that wait on the client. |

## Principles

- **Logic decides, and the edge waits.**
  Review and the state of the app are state machines.
  They do no IO, and they never wait.
  The edge is async: it owns the sockets, the processes, the timers and the tasks, and it calls a state machine with what happened.
  See [the crate layout](crates.md#review-is-a-state-machine).
- **The inbox is generic, and a source maps its data into it.**
  The daemon states the worktrees and sessions that its overview knows as rows, when that data changed, and the pull requests of forges are attached to the rows that name their branch.
  Nothing new scans, watches a file system or installs a git hook, and nothing reads a working tree.
  Review reads commits, in clones it keeps itself.
  An agent is followed through its session, and the draft pull request it opens when it starts.
- **Everything reaches review as a stream.**
  A feed hands review what changed, and the control plane streams it to the app.
  One feed is told by its forge and one has to ask, and review cannot tell which.
  See [where review gets its data](sources.md).
- **komrade owns reviews.**
  What I say about a change is kept by komrade and never posted to a forge.
  Agents act on what komrade holds.
- **It works without the internet.**
  What forges last said, every diff that was fetched, the marks and the reviews need nothing but my machine, and a Forgejo at home needs the home network.
  See [without the internet](#without-the-internet).
- **Features react through events.**
  A feature says what happened, and the daemon routes that to whoever reacts.
  No feature names another.
  See [events](events.md).
- **One task owns review.**
  A single task in the daemon holds the state machine and feeds it one input at a time: a delivery, an event, an operation, content that arrived.
  Nothing locks, and every change has one order.
- **Slow work never holds review up.**
  A fetch takes a moment, and asking a forge takes seconds.
  The edge runs both elsewhere and hands the result to review as an input.
  The stream of a change says that its commits are on their way, and brings them when they arrive.
- **A follower gets states.**
  Review tells the control plane what a repository's part of the inbox is now, and what a change that someone has open is now, each under a revision.
  A client that applies every message holds what review holds.
- **Work happens only while someone looks.**
  The control plane counts the followers of the inbox, and of each change.
  Review tells each feed to work while the inbox has one, and which pull requests someone has open.
  Nothing is asked, and nothing is fetched, while no app is open.
- **Nothing runs by the clock.**
  A forge that can tell, tells.
  GitHub cannot, so it is asked when something says that I look: the app opens, its window comes to the front, a review screen opens, I press refresh.
  In between, what GitHub said is shown with its age.
  That is review's own signal: the idle timer of the session overview plays no part.
- **A diff comes from git.**
  A forge names the commits of a pull request, and git reads them in a clone that review keeps.
  It reaches review as patches, and no forge hands one over.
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
  BIN["komrade daemon<br/>the binary"] -->|builds| PARTS["review's clones · the adapter of each forge · the workspace context · the event bus · review's configuration"]
  BIN -->|builds| FP["machine client · session registry · mesh"]
  subgraph D["komrade-daemon: the composition root"]
    R["routes every event to the inputs it becomes"]
    M["mounts review on the control plane"]
    S["serves the control plane on the daemon's socket"]
  end
  PARTS -->|handed in| D
  FP -->|handed in| D
```

- **The binary builds the parts.**
  `komrade daemon` names the concrete ones: review's clones, the adapter of each forge this machine has, GitHub's always and one for each host of `[review.forges]`, the workspace context over SQLite, and the bus in memory.
  `komrade-dev` builds others, all from `komrade_review_memory`: pull requests from a list, and no file.
  Adding a forge is one line there.
- **The daemon assembles them.**
  It mounts review on the control plane, and routes events.
  It builds nothing itself, and holds no logic of review.
- **The daemon routes events with one `match`.**
  Every event of every feature has an arm that says which inputs it becomes.
  See [who wires them](events.md#who-wires-them).
- **Review reads nothing of the machine.**
  It asks no session, no worktree and no overview for anything: it hears the branches that a source of rows states, and the daemon is that source, from what its overview knows.
  What the session picker reads, and when the overview asks GitHub, stay as they are.
- **Every daemon mounts review.**
  It costs nothing where nobody follows it: a daemon on a headless devbox never asks a forge, and needs no login to one.

## One change, end to end

An agent pushed two commits to the draft pull request it opened when it started.
I come back to HQ, and open that pull request.

```mermaid
sequenceDiagram
  participant F as GitHub
  participant A as GitHub's adapter
  participant G as Review's clones
  participant R as Review
  participant C as Control plane
  participant S as App state
  participant W as Window

  W->>S: the window comes to the front
  S->>C: refresh
  C->>R: the operation
  R->>A: ask now
  A->>F: one query: what I opened, and what asks for my review?
  F-->>A: both lists: pull request 104 has a new head
  A->>R: Delivered, the whole set
  Note over R: The head moved.<br/>The read mark names the old one: unread.
  R->>C: Publish(repository changed, revision 42)
  C->>S: the inbox: change, revision 42
  S->>W: the row gets its dot
  W->>S: I open the row
  S->>C: follow the change of pull request 104
  C->>R: this change has a follower
  Note over R: Its head is not in the clone.
  R->>G: Fetch(the ref of its head)
  G->>F: git fetch
  F-->>G: the commits
  G->>R: Fetched, with the commits and the patches
  Note over R: Compared with the diff of the seen mark.
  R->>C: Publish(the change, revision 1)
  C->>S: the change: its files, with what is new
  S->>W: the diff, new lines with a yellow edge
```

GitHub was asked because I came back: it cannot tell, and nothing asks it by the clock.
Had the window stayed in front untouched, the row would have kept saying `as of 14:02` until I pressed refresh.
A Forgejo would have told the adapter with a webhook when the agent pushed, and everything from `Delivered` on would be the same.

## Without the internet

komrade is used on my own network and my own fleet, and has to work when the internet does not.

| It still works | From |
|---|---|
| The inbox as the forges last told it, with its stacks, shown as old | Review's own files. |
| Every diff whose head was fetched, and what is new since my last look | Review's clones, and the diff review kept. |
| Read, unread, seen and viewed | Review's own files. |
| Reviews: writing them, reading them, handing one to a session | The workspace. |
| Sessions on other machines of mine | The mesh, on the home network: its relay runs there already. See [the mesh without the internet](fleet.md#without-the-internet). |
| Pull requests of a Forgejo in the homelab, as they change, and their diffs | The home network. |
| The description, the checks and the timeline of a pull request I opened a screen of | Review's own files, shown as old. |

| It needs the internet | Why |
|---|---|
| Anything new from GitHub: a new pull request, a check that finished, a description that changed | GitHub is on the internet. |
| The diff of a pull request on GitHub whose head review never fetched | Only GitHub has those commits. |
| Merging a pull request on GitHub, and `git push` or `git fetch` to it | The same. |
| Reaching a machine of mine that is not on the home network | It is somewhere else. |

That is the whole list.
Nothing in it stops me from reading and reviewing what was fetched.

## The fleet

Sessions will run on several machines.
The fleet is set aside for now, and review is built for one machine.
The design holds for more, because of where each fact lives.

| Fact | Lives | Known by |
|---|---|---|
| A pull request, its commits, its checks, its description | On its forge | Review, through the adapter of that forge, and from what it kept |
| What a pull request changes | In the commits its forge has, and in review's clone once they were fetched | Review, through git |
| A session, and whether it is alive | On its machine | The daemon of that machine |
| My reviews: comments, threads, verdicts | In the workspace of the daemon I review on | Review, in the home daemon |
| What I read and saw | In the same workspace | The same |
| What I look at | In the app | The app |

- **A pull request is the same wherever its session runs.**
  An agent on a devbox pushes to the forge, and review hears of it from the forge, as it does for an agent on the laptop.
  Review needs nothing from the other machine.
- **Review is followed where I sit.**
  The app follows the review of its home daemon, and that daemon asks the forges and keeps the clones.
- **A session on another machine is a label.**
  Once [the fleet is in the inbox](../plan.md#27-the-fleet-in-the-inbox), the fleet says which session works on which branch, on whichever machine, and review shows it next to the change.
- **A daemon has one workspace.**
  My reviews and my marks are kept by the daemon the app talks to, in its [workspace](../domains/reviewing.md#the-workspace).
  The daemon of the machine that a [factory](../domains/factory.md) names, later, keeps that factory's issues in its own.
  Nothing copies a workspace between daemons: see [reviews in a fleet](../domains/reviewing.md#reviews-in-a-fleet).
  An agent on the devbox hears of a review when I hand it to its session.
- **Only what a machine alone knows crosses the mesh.**
  Daemons exchange reports, in `komrade-protocol`.
  Later, a finished review is handed to the machine of the factory that owns its change: see [verdicts on another machine](events.md#verdicts-on-another-machine).
  No operation and no pull request travels between machines.
- **The app never talks to another machine.**
  Its home reaches the fleet for it.

Actions on a session of another machine, such as opening it or sending it my review, go to the fleet, not to review.
They wait for the fleet's own work: see [the plan](../plan.md#27-the-fleet-in-the-inbox).

## What is kept

| What | Where | Lost on a restart |
|---|---|---|
| The changes, their stacks, the inbox | The memory of review | Yes, and built again from what forges last said. |
| What each forge last said: summaries, and the content of opened pull requests | The workspace: `workspace.db` in the data directory | No. It is shown as of the moment the forge said it, and as old when the forge does not answer. |
| The commits of every head that was fetched | Review's clones, in the data directory | No. |
| Marks, and the diffs of the seen marks | The same | No. |
| My reviews, with their threads and the diffs they were made on | The same | No. |
| Settings of the app | `hq.toml` in the configuration directory | No. |
| Recently opened | A file of the app in the data directory | No. |

The workspace is one SQLite database for now, behind [a context that defines its stores](crates.md#the-workspace-context).
Every location comes from `komrade-dirs`: a binary resolves the directories once, and hands each part the path it needs.

## Configuration

Review reads its settings from `[review]` in the global configuration, `~/.config/komrade/config.toml`, and from no repository's `.komrade.toml`.
The binary reads the file, and hands each part its own configuration.

| Setting | Meaning | Default |
|---|---|---|
| `review.pull_request_limit` | The most open pull requests read of one forge. | 200 |
| `fetch_ahead` | How many unread changes have their head fetched before I open them, while the inbox is followed. [Where it is set](../open-questions.md#where-fetch_ahead-is-set) is open: here, or with review's clones. | 10 |
| `review.keep_marks` | How long the marks and the reviews of a change are kept once its branch has no open pull request. | 30 days |
| `review.forges."<host>"` | A forge other than `github.com`, by the host of its remotes: its kind, its token, and the secret of its webhook. In the global configuration alone. | None. `github.com` is built in and has no entry. |

Nothing tunable is a constant in the code: a limit or a size that someone may want to change is a setting with a name and a default.
No setting is an interval: nothing in review runs by the clock.

## Processes

| Command | Starts | Use |
|---|---|---|
| `komrade daemon` | The daemon, with review mounted over its clones and the forges of the machine | Every day. |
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
