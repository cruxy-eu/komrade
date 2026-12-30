# Target architecture

komrade is built from three kinds of parts.

- A **client** shows and asks: HQ, the picker, the CLI, the menu bar item, and the hook of an agent.
- A **feature** holds logic behind the control plane: fleet, workspaces, sessions, the Walkie Talkie, orchestration, Komrades, the journal, review.
- The **daemon** runs on every machine.
  It mounts the features in the roles its machine has, serves the control plane, and routes their events.

A client talks to one daemon, the one of its own machine, which these documents call its **home**.
Its home reaches the other machines for it.

| Document | What it covers |
|---|---|
| [The daemon, tmux and the mesh](fleet.md) | The daemon and its roles, sessions in tmux, the terminal in HQ, how a machine reconciles, iroh, trust and pairing, and who talks to whom. |
| [Agents, hooks and status](agents.md) | How an agent CLI is started, what its hooks report, how its status is known, how mail reaches it and leaves it, and the skills komrade ships. |
| [Addresses](addresses.md) | The four forms of an address, who hands out each name, where a mailbox lives, and how an address is resolved. |
| [Control plane](control-plane.md) | The API between a daemon and its clients, and between two daemons: operations, live streams, revisions, who asks, and the features. |
| [Events](events.md) | How features tell each other what happened, and how the host wires them. |
| [Where review gets its data](sources.md) | The generic inbox, pull requests as a stream, what runs while someone looks, and where a diff is read. |
| [Identity](identity.md) | Every entity per district and what identifies it, and what is definition, kept state and live state. |
| [Crate layout](crates.md) | The rules between the crates, and a file for each group with what every crate of it holds and depends on. |

[The diagram](diagram.html) shows the model, where state lives, the components, six interactions, the crates and the build order on one page.
[The page on changes and items](../changes-and-items.html) shows review and the inbox as two parts, the heads of a change, and every event of review with who listens.
Open the files in a browser.

## Components

```mermaid
flowchart LR
  subgraph clients["Clients, on my machine"]
    HQ["HQ"]
    PK["The picker · the CLI<br/>the menu bar item"]
  end

  subgraph daemon["A daemon: komrade_daemon"]
    CP["Control plane<br/>operations · live streams · who asks"]
    RT["Event routing<br/>one exhaustive match"]
    JO["Journal"]
    FD["Fleet<br/>the directory · placement"]
    subgraph hub["As the hub of a factory"]
      WSH["Workspaces<br/>names · what should be"]
      WT["Walkie Talkie"]
      OR["Orchestration"]
      RV["Review"]
      AR[("Archive<br/>SQLite")]
    end
    subgraph machine["As a machine"]
      RC["Workspaces<br/>the reconcile loop"]
      SE["Sessions<br/>tmux · agents · hooks to status · terminals"]
    end
    subgraph home["As the home of a Komrade"]
      KO["Komrades<br/>triggers · wakes"]
    end
  end

  TM(["tmux"])
  GIT(["git"])
  CLI(["Agent CLIs"])
  FG(["Forges"])
  OTHER["Other daemons of the fleet"]

  HQ <-->|Unix socket| CP
  PK <-->|Unix socket| CP
  CLI -->|komrade hook, on the Unix socket| CP
  CP <--> hub
  CP <--> machine
  CP <--> home
  hub --> RT
  machine --> RT
  home --> RT
  RT --> JO
  SE --> TM
  RC --> GIT
  SE --> CLI
  RV --> GIT
  RV -.-> FG
  hub --> AR
  CP <-->|the mesh, iroh| OTHER
```

| Component | Responsibility |
|---|---|
| **Control plane** | Carry operations to a feature and its live state to whoever follows it, and say who asks. The same on the Unix socket and, proposed, over the mesh. |
| **Event routing** | Turn what one feature says happened into inputs of the others, and into entries of the journal. One function of the host. |
| **Fleet** | Hold the fleet directory, say which roles this daemon has, and pick the machine for a workspace. |
| **Workspaces, as a hub** | Name the workspaces of the projects of its factories, and hold what each should be and what its machine says it is. |
| **Workspaces, as a machine** | Make true what is bound to this machine: a clone, and a worktree of each repository. Report what is there. |
| **Sessions** | Run the sessions of this machine in tmux, in a workspace, in the home of a Komrade or in a plain directory. Start the agents in them, turn what their hooks report into a status, and serve the terminal of each. Know each agent CLI as data, through `komrade_agents`. |
| **Walkie Talkie** | Keep mail, decide how each message reaches its recipient, and hand it to another machine until it has arrived. |
| **Orchestration** | Hold missions, tasks, dispatches and gates, promote what is ready, and notice a worker that stopped. |
| **Komrades** | Decide when each Komrade that lives here wakes, and with what brief. |
| **Review** | Build the inbox, with the roll-up of each workspace, hold the changes and their stacks, the marks and my reviews. |
| **Journal** | Number and keep what happened. |
| **Archive** | Keep what must outlive the process, for every feature, in one SQLite database. |

Every one of these but the control plane, the archive and the adapters to tmux, git, the agent CLIs and the forges is a state machine without IO.

## Principles

- **Logic decides, and the edge waits.**
  A feature is a state machine: `handle(input, now) -> Vec<Output>`.
  It does no IO, and it never waits.
  The edge is async: it owns the sockets, the processes, the timers and the tasks, and it calls a state machine with what happened.
  See [the sans-IO guideline](../guidelines/sans-io.md) and [the crate layout](crates.md).
- **One task owns a feature.**
  A single task in the daemon holds each state machine and feeds it one input at a time.
  Nothing locks, and every change has one order.
- **Slow work never holds a feature up.**
  A fetch, a clone and asking a forge take a moment.
  The edge runs them elsewhere and hands the result back as an input.
- **A feature is mounted in a role.**
  The same code runs in every daemon.
  What a daemon does with it follows from the [fleet directory](../domains/fleet.md#the-fleet-directory): it keeps the state of the factories it is the hub of, it makes true what is placed on it, and it wakes the Komrades that live on it.
- **Every piece of state has one writer.**
  The hub of a factory, the machine that runs something, or the home of a Komrade.
  Nothing is merged but the fleet directory.
- **What a machine runs is found, never kept.**
  tmux, git and the file system are the truth of a machine.
  Its daemon reads them and reports, and a restart loses nothing.
- **A follower gets states.**
  A feature tells the control plane what something is now, under a revision.
  A client that applies every message holds what the feature holds.
- **Features react through events.**
  A feature says what happened, and the host routes that to whoever reacts.
  No feature names another.
  See [events](events.md).
- **Mail, tasks and entries are kept before anything acts on them.**
  A busy agent, a daemon that restarts and a machine that is off lose nothing.
- **Everyone who asks is known.**
  A request comes from me, from a session, from a Komrade or from a machine, and a feature is told which.
  See [addresses](addresses.md#who-a-sender-is).
- **An agent is reached through its own hooks.**
  komrade installs them for the sessions it starts.
  They say what the agent is doing, and they hand it its mail.
  See [agents, hooks and status](agents.md).
- **Work happens only while someone looks, and nothing runs by the clock.**
  A forge is asked when I come to the inbox or open a change.
  A Komrade's schedule is the one clock, and it is a trigger that I set.
- **A diff comes from git.**
  A forge names the commits of a pull request, and git reads them in a clone that review keeps.
- **Every client is one client.**
  Everything HQ does is an operation, so the picker, the CLI, an agent and a test can do it too.

## The host

`komrade_daemon` is everything a daemon embeds, assembled from parts that a binary hands it.

```mermaid
flowchart TB
  BIN["komrade daemon<br/>the binary"] -->|builds| PARTS["the archive over SQLite · the mesh · the git adapter and the machine layer<br/>the agent CLIs it knows · review's clones · the adapter of each forge<br/>each feature's configuration"]
  subgraph H["komrade_daemon: the composition root"]
    M["mounts each feature, in the roles of this machine"]
    R["routes every event to the inputs it becomes, and to the journal"]
    S["serves the control plane: the Unix socket, and the mesh"]
  end
  PARTS -->|handed in| H
```

- **The binary builds the parts.**
  `komrade daemon` names the concrete ones.
  `komrade-dev` builds others, in memory, with seeded factories, projects, workspaces, mail and a board.
- **The host assembles them.**
  It mounts the features and routes their events.
  It builds nothing itself, and holds no logic of a feature.
- **The host routes events with one `match`.**
  Every event of every feature has an arm that says which inputs it becomes, and which entry of the journal.
  A new event does not compile until the host says what happens to it.
- **The roles follow the directory.**
  When a factory's hub becomes this machine, the host mounts its state here.
  A daemon that is the hub of nothing and the home of nobody runs what is placed on it, and keeps almost nothing.

## One piece of work, end to end

I ask for a workspace in `komrade`, an agent works in it, and I review what it did.

```mermaid
sequenceDiagram
  participant Me as HQ
  participant H as Hub of komrade
  participant M as The machine it is placed on
  participant A as The agent
  participant R as Review

  Me->>H: workspaces.start: a prompt, anywhere, Claude Code
  Note over H: Names it komrade/fix-inbox.<br/>Binds it to a machine.
  H->>M: what is bound to you
  Note over M: A worktree. Then sessions starts a tmux session,<br/>the agent with its hooks and its address.
  M->>H: its status
  H->>Me: the row, in the inbox
  A->>M: hook: a tool starts
  M->>H: the session works
  H->>Me: the glyph turns
  A->>H: komrade ask: a question to me
  H->>Me: it waits for me
  Me->>H: my answer
  H->>A: handed over at its next tool boundary
  A->>M: hook: the turn ends
  M->>H: the session is done
  Note over A: It pushed its branch,<br/>and opened a pull request.
  R->>Me: the change, unread
  Me->>R: I open it: its files, from git
  Me->>R: changes requested
  R->>H: the verdict, an event
  H->>A: my review, as mail
```

On one machine the hub and the machine are the same daemon, and every arrow between them is an input to a state machine.
Across machines the same arrows are operations and live streams over the mesh.
How [one change reaches the screen](sources.md) is unchanged.

## Without the internet

komrade is used on my own network and my own fleet, and has to work when the internet does not.

| It still works | From |
|---|---|
| Workspaces, sessions and agents, on every machine of mine at home | tmux, and the mesh on the home network: its relay runs there. See [the mesh without the internet](fleet.md#without-the-internet). |
| Mail, the board, missions and gates | The hub of each factory. |
| The journal | The archive of each daemon. |
| The inbox as the forges last told it, with its stacks, shown as old | The archive. |
| Every diff whose head was fetched, and what is new since my last look | Review's clones, and the diff review kept. |
| Read, unread, seen and viewed, and my reviews | The archive. |
| Pull requests of a Forgejo in the homelab, as they change | The home network. |

| It needs the internet | Why |
|---|---|
| An agent CLI that talks to its model | The model is on the internet. |
| Anything new from GitHub, and `git push` or `git fetch` to it | GitHub is on the internet. |
| An issue of a tracker | The same. |
| Reaching a machine of mine that is not on the home network | It is somewhere else. |

That is the whole list.

## Where each fact lives

| Fact | Lives | Written by |
|---|---|---|
| The fleet directory | On every machine, a copy each | Any machine. The later write of an entry wins. |
| The workspaces of a factory's projects, its mail, missions, tasks, reviews and marks | In the archive of its hub | The hub. |
| A directory, a worktree, a tmux session, the status of an agent | On the machine that runs it. Never kept. | That machine. |
| A Komrade's triggers, its mailbox, its home and its memory | On its home machine | That machine, and the Komrade for its memory. |
| What happened | In the journal of each daemon | That daemon. |
| A pull request, its commits, its checks | On its forge, and what review kept of it | The forge. |
| What I look at | In the client | The client. |

Proposed: reviews and marks live at the hub of the factory of the change.
See [open questions](../open-questions.md#where-reviews-live).

## What is kept

| What | Where | Lost on a restart |
|---|---|---|
| The fleet directory | The archive: `archive.db` in the data directory | No. |
| The resources of the factories a daemon is the hub of: workspaces, as wanted and as last reported | The same | No. What runs is read again from tmux and git. |
| The sessions a machine runs: their places, their names, what each was started with | The archive | No. Whether each is live is read again from tmux. |
| Whether I told a daemon to stop, and whether it asks GitHub | The archive of that daemon: see [where that is kept](fleet.md#where-that-is-kept) | No. |
| Mail, safehouses, what is owed to other machines | The same | No. |
| Missions, tasks, dispatches, gates | The same | No. |
| Marks, kept diffs, reviews, what each forge last said | The same | No. |
| The commits of every head that was fetched | Review's clones, in the data directory | No. |
| The journal | The archive of that daemon | No, for as long as retention keeps it. |
| The home and the memory of a Komrade | A directory for each, in the data directory | No. |
| The key of the daemon | `secret.key` in the data directory | No. |
| The status of a session, the inbox, the board as a view | The memory of a feature | Yes, and built again from what is there. |
| Settings of the app, and what was opened last | Files of the app | No. |

Every location comes from `komrade_dirs`: a binary resolves the directories once, and hands each part the path it needs.

## Configuration

What I declare for the fleet is in the fleet directory, and I change it with the CLI or HQ, from any machine.
No file on a machine says what the fleet should do.

| In the fleet directory | Changed with |
|---|---|
| Machines, their labels and their capacity | `komrade machine` |
| Factories: their aliases, hub, and who works the board | `komrade factory` |
| Projects: their factory, repositories, default set, codes and aliases, and their directory on each machine | `komrade project` |
| Komrades: their factory, their home, their agent CLI and model, their triggers | `komrade roster` |

What is left in `~/.config/komrade/config.toml` is about this machine alone, and the binary hands each part its own.

| Setting | Meaning |
|---|---|
| `[daemon] relay_url` | The relay of the mesh. Without it a daemon is local: a fleet of one. |
| `[daemon] workspaces_root` | Where komrade makes the directory of a project that I select none for. `projects` in the data directory when it is not set. |
| `[review]` | As today: `pull_request_limit`, `fetch_ahead`, `keep_marks`, `keep_content`, `largest_diff`, and the forges other than GitHub. |
| `[journal]` | The tail, and for how many days and up to how many entries it is kept. |
| `[agents.<cli>]` | Where an agent CLI is, and its default model. |

Nothing tunable is a constant in the code.
`[projects.<name>]` is gone: a [project](../domains/workspaces.md#project) of the fleet replaced it.
No entry of it is turned into one: I declare each project, and it is kept in the archive, in SQLite.
Where a project is on a machine is in the [fleet directory](../domains/fleet.md#the-fleet-directory), and in no file I edit.

## Processes

| Command | Starts | Use |
|---|---|---|
| `komrade daemon` | The daemon, with every feature mounted | Every day, as a service of my user. |
| `komrade-dev` | The same host over seeded parts in memory | Working on komrade without a worktree, a forge or tmux. |
| `komrade_hq` | The desktop app, which connects to the daemon's socket | Every day. |
| `komrade_hq --fixtures` | The desktop app over data of its own, with no daemon | Working on how the app looks. |
| `komrade pick` | The picker | From inside tmux. |
| `komrade hook` | Nothing that stays: it runs for one event of an agent | By an agent's hooks. |

## What this design replaces

| Before | Now |
|---|---|
| A session that was a worktree, a branch, a prompt and a tmux session in one | A [workspace](../domains/workspaces.md#workspace), and the [sessions](../domains/sessions.md#session) in it, or a free session in a plain directory. |
| A project of `[projects.<name>]`: directories in the configuration of one machine | A [project](../domains/workspaces.md#project), declared for the fleet, in a [factory](../domains/workspaces.md#factory). |
| A factory as a later district of issues, workflows and an orchestrator | [Orchestration](../domains/orchestration.md) and [Komrades](../domains/komrades.md). |
| The sessions feature and the fleet view, as a sketch | The features `workspaces`, `sessions` and `fleet`: `sessions` is a feature of its own, next to `workspaces`. |
| Trust that goes one way, pair by pair | Proposed: [one trust list](../open-questions.md#one-trust-list) for the fleet. |
| The control plane on one machine, and `komrade-protocol` between machines | Proposed: [the control plane over the mesh](../open-questions.md#the-control-plane-over-the-mesh). |
| An event bus that keeps nothing | The same routing, and the [journal](../domains/journal.md) that keeps what it carried. |
| Handing a review to a session as typed text | A message of the [Walkie Talkie](../domains/walkie-talkie.md), delivered through the agent's hooks. |
| `komrade-api-*`, and the overview and the sources of the session picker, which are gone | The control plane, for every client. |
| `docs/target.md`, with seats and agent definitions | Removed. A workspace is the seat, and there are no agent definitions. |
