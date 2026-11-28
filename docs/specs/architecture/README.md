# Target architecture

The PR review app is built from three kinds of parts.

- The **desktop app** is a window.
  It shows review and takes my keys.
- A **feature** holds logic behind the control plane.
  Review is the first one.
- The **daemon** runs on every machine.
  It manages the fleet of sessions, hosts the control plane and mounts the features.

The app talks to one daemon, the one of its own machine, which these documents call its **home**.

| Document | What it covers |
|---|---|
| [Sessions, machines and the mesh](fleet.md) | The daemon, sessions in tmux, the overview, iroh, trust and pairing, and what the fleet still has to build. |
| [Control plane](control-plane.md) | The API between a daemon and its clients: operations, live streams, revisions, and what review says over it. |
| [Crate layout](crates.md) | The crates of the workspace, what each one holds, which ones are sans-IO, and how the IO edge drives them. |

The [interactive diagram](diagram.html) shows one pull request on its way to the screen, where each part runs in a fleet, and every crate with its dependencies.
Open the file in a browser.

## Components

```mermaid
flowchart LR
  gh["GitHub"] -->|gh pr list| FEED

  subgraph daemon["Home daemon"]
    FEED["Feed<br/>polls, later listens"] -->|deliveries| RV
    CONTENT["Content<br/>gh, one pull request"] <--> RV
    LOCAL["Local changes<br/>git, the checkouts of this machine"] <--> RV
    RV["Review<br/>state machine<br/>summaries · stacks · inbox · marks"]
    FLEET["Fleet<br/>sessions · worktrees"] -->|checkouts| RV
    RV <-->|operations · changes| CP["Control plane<br/>HTTP + WebSocket<br/>on the daemon's socket"]
    RV <--> MARKS[("review.toml")]
  end

  gh <-->|gh api| CONTENT
  CP <-->|operations · live stream| CLIENT

  subgraph app["Desktop app"]
    CLIENT["Review client"] --> STATE["App state<br/>selection · panels · palette"]
    STATE --> UI["gpui<br/>windows · keys"]
    UI -->|commands| STATE
  end

  FLEET -.->|mesh, later| other["Daemons of other machines"]
```

| Component | Responsibility |
|---|---|
| **Review** | Hold the summaries of the watched repositories, build the stacks, compute the inbox from the checkouts, keep the marks, keep the content of opened pull requests, and work out what is new in a diff. It is a state machine: it does no IO and never waits. |
| **Feed** | Bring the open pull requests of each watched repository, whole. Poll while someone follows review, and rest otherwise. |
| **Content** | Fetch the description, files, checks and threads of one pull request, and the diff at a commit. Later, write reviews and comments. |
| **Local changes** | Read what a checkout without a pull request changes against its base, from the checkout, through git: a summary of each, and the diff of the one I open. |
| **Fleet** | Know the sessions and worktrees of every machine of the fleet, and hand review the checkouts. |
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
- **One task owns review.**
  A single task in the daemon holds the state machine and feeds it one input at a time: a delivery, a new set of checkouts, an operation, content that arrived.
  Nothing locks, and every change has one order.
- **Slow work never holds review up.**
  Running `gh` takes seconds.
  The edge runs it elsewhere and hands the result to review as an input.
  An operation that needs content that is not there yet is answered when the content arrives, and the operations behind it do not wait for it.
- **A follower gets states.**
  Review tells the control plane what a repository's part of the inbox is now, under a revision.
  A client that applies every message holds what review holds.
- **Nothing asks GitHub while nobody looks.**
  The control plane counts the followers of review's stream.
  Review tells the feed to work while there is one.
  That is review's own signal: the idle timer of the session overview plays no part.
- **A diff is a diff.**
  A pull request's diff comes from GitHub, and a local change's diff comes from git.
  Both reach review as patches, and nothing after that point knows which it was: not the diff crate, not the API, not the app.
- **GitHub is asked as me.**
  The feed and the content use the login of `gh` on the home machine.
  komrade keeps no token.
- **The app is one client.**
  Everything it does is an operation, so the CLI and a test can do it too.

## The daemon hosts

The daemon's own job is the fleet of sessions.
For everything else it is a host: it mounts features and decides nothing for them.

```mermaid
flowchart TB
  BIN["komrade daemon<br/>the binary"] -->|builds| PARTS["feed · content · marks file · review's configuration"]
  BIN -->|builds| FP["machine client · session registry · mesh"]
  subgraph D["komrade-daemon: the composition root"]
    A["fills review's checkouts from the fleet"]
    M["mounts review on the control plane"]
    S["serves the control plane on the daemon's socket"]
  end
  PARTS -->|handed in| D
  FP -->|handed in| D
```

- **The binary builds the parts.**
  `komrade daemon` names the concrete ones: the polling feed, the content through `gh`, the file of the marks.
  `komrade-dev` builds others, all from `komrade_review_memory`: a feed that delivers seeded pull requests, content from a table and no file.
  Swapping the feed for webhooks is one line there.
- **The daemon assembles them.**
  It mounts review on the control plane, and hands review the checkouts of its fleet.
  It builds nothing itself, and holds no logic of review.
- **Filling the checkouts changes nothing else.**
  While someone follows review, the daemon looks at its worktrees and sessions at `review.checkout_interval`, and reads the remote of each clone once.
  It does not wake the [overview](fleet.md#worktrees-projects-and-the-overview): what the session picker reads, and when the overview asks GitHub, stay as they are.
- **Every daemon mounts review.**
  It costs nothing where nobody follows it: a daemon on a headless devbox never asks GitHub, and needs no `gh` login.

## One change, end to end

An agent pushes two commits to the branch of `#104`.

```mermaid
sequenceDiagram
  participant G as GitHub
  participant F as Feed
  participant X as Content
  participant R as Review
  participant C as Control plane
  participant A as App state
  participant W as Window

  F->>G: gh pr list -R cruxy-eu/komrade
  G-->>F: every open pull request
  F->>R: Delivered(repository, summaries)
  Note over R: #104 has a new head commit.<br/>Its read mark names the old one: unread.
  R->>C: Publish(repository changed, revision 42)
  C->>A: change, revision 42
  Note over A: The selection stays on #104.
  A->>W: the row of #104 gets its dot
  A->>C: get-content #104
  C->>R: the operation
  Note over R: The content of the new head is not there.
  R->>X: Fetch(#104, the new head)
  X->>G: gh api
  G-->>X: files, checks, threads
  X->>R: ContentArrived
  R-->>C: the answer: content, with what is new
  C-->>A: the answer
  A->>W: the diff, new lines with a yellow edge
```

Review asks the content, not the feed, for what `#104` holds now.
The feed goes on polling on its own schedule, and other operations are answered while this one waits.

## The fleet

Sessions will run on several machines.
The design holds for that because of where each fact lives.

| Fact | Lives | Known by |
|---|---|---|
| A pull request, its checks, its threads | On GitHub | Review, through the feed and the content |
| A worktree and the branch it has checked out | On its machine | The daemon of that machine |
| Whether a session is alive | On its machine | The daemon of that machine |
| Work that has no pull request: unpushed commits, uncommitted changes | In the worktree, on its machine | The daemon of that machine, through git |
| What I read and reviewed | With me | Review, in the home daemon |
| What I look at | In the app | The app |

```mermaid
flowchart LR
  subgraph laptop["laptop: where I sit"]
    APP["Desktop app"]
    subgraph HD["Home daemon"]
      RV["Review"]
      FV["Fleet view"]
      FV -->|checkouts| RV
    end
    LS["Sessions and worktrees<br/>of the laptop"] --> FV
    APP <-->|control plane| RV
  end

  subgraph devbox["devbox"]
    DD["Daemon"] --- DS["Sessions and worktrees<br/>of the devbox"]
  end

  DD -->|mesh: its report| FV
  RV <-->|gh| GH["GitHub"]
  DS -->|git push| GH
```

- **Review runs once, at home.**
  A pull request is a fact about GitHub, so asking for it from every machine would ask the same question several times, with several logins.
  The marks are mine, so they belong where I sit.
- **A session on another machine reaches review as a checkout.**
  The devbox reports its worktrees to the home daemon, each with its repository and its branch.
  The fleet view turns them into checkouts.
  Review selects the pull request by repository and branch, and never needs the worktree itself.
- **Only what a machine alone knows crosses the mesh.**
  Daemons exchange what they know about sessions and worktrees, in `komrade-protocol`.
  No operation of review and no pull request travels between machines.
- **A local change is read where its worktree is.**
  Only that machine can run git in the worktree.
  Its daemon reports the summary of each local change with its worktrees, and answers a request for the diff of one, over the mesh.
  The home daemon hands both to review through the same contract that git fills for its own machine, so review cannot tell the two apart.
  The first version reads the checkouts of the home machine alone: a checkout elsewhere gets its row and its diff in [a later step](../plan.md#20-local-changes-on-other-machines).
- **The app never talks to another machine.**
  Its home reaches the fleet for it.
- **Review does not change when the fleet arrives.**
  With one machine, the checkouts come from that machine.
  With more, more checkouts arrive through the same contract.

Actions on a session of another machine, such as opening it or sending it my comments, go to the fleet, not to review.
They wait for the fleet's own work: see [the plan](../plan.md#19-the-fleet-in-the-inbox).

A second computer where I sit, with its own app and its own home daemon, has its own review and its own marks.
See [open questions](../open-questions.md#marks-on-two-computers).

## What is kept

| What | Where | Lost on a restart |
|---|---|---|
| Summaries, stacks, the inbox | The memory of review | Yes, and read again from GitHub when someone follows. |
| Content | The memory of review | Yes, and fetched again when a pull request is opened. |
| Marks | `review.toml` in the data directory of the home daemon | No. |
| The reviewed diffs of local changes | Files next to `review.toml` | No. |
| Settings of the app | `desktop.toml` in the configuration directory | No. |
| Recently opened | A file of the app in the data directory | No. |

There is no database.
Every location comes from `komrade-dirs`: a binary resolves the directories once, and hands each part the path it needs.

## Configuration

Review reads its settings from `[review]` in komrade's `config.toml`.
The binary reads the file, and hands each part its own configuration.

| Setting | Meaning | Default |
|---|---|---|
| `review.poll_interval` | The time between two questions about the same repository. | 60 seconds |
| `review.pull_request_limit` | The most open pull requests read of one repository. | 200 |
| `review.checkout_interval` | The time between two looks at the worktrees and sessions, while someone follows review. | 5 seconds |
| `review.local_change_interval` | The time between two looks at the checkouts that have no pull request, while someone follows review. | 10 seconds |
| `review.fetch_ahead` | How many unread pull requests have their content fetched before I open them. | 10 |
| `review.keep_marks` | How long the marks of a merged or closed pull request are kept. | 30 days |

Nothing tunable is a constant in the code: an interval, a limit or a size that someone may want to change is a setting with a name and a default.

## Processes

| Command | Starts | Use |
|---|---|---|
| `komrade daemon` | The daemon, with review mounted over the polling feed | Every day. |
| `komrade-dev` | The same daemon over seeded sessions and seeded pull requests | Working on the app without GitHub. |
| `komrade_desktop` | The desktop app, which connects to the daemon's socket | Every day. |
| `komrade_desktop --fixtures` | The desktop app over data of its own, with no daemon | Working on how the app looks. |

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
| A build order of ten steps | The fleet's part is [what is still to build](fleet.md#what-is-still-to-build). The PR review app has [its own plan](../plan.md). |
