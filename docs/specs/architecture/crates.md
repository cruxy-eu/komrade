# Crate layout

The PR review app adds a set of small crates to the workspace.
Each one holds one district of the [town plan](../townplan/README.md), or one side of a contract between two.
This document describes the target layout: the new crates, the existing crates they lean on, and the rules between them.
The [plan](../plan.md) says in which order they arrive.

## Names

A new crate is named with underscores, never hyphens, and its name starts with `komrade_`.
The name in `Cargo.toml`, the directory and the path in code are then one string, so one search finds all three.
The crates of one group share a directory, and every directory carries the full name of its crate: `crates/komrade_review/komrade_review_api` holds `komrade_review_api`.

The crates that exist today keep their hyphenated names and their place.
The two kinds are easy to tell apart, and the [rules of this document](#checks) bind the crates with underscores.

## Principles

- **Logic is sans-IO.**
  A sans-IO crate has no async code, no sockets, no file access, no processes, no threads, no system clock, no environment and no global randomness.
  It takes inputs and the current time as arguments, and returns what should happen.
  Tests drive it with plain function calls.
- **IO lives at the edge.**
  Only a few crates touch the network, the file system, a process or a runtime.
  They are async and thin, and they call the sans-IO crates.
  No crate comes in a blocking and an async variant.
  See [the IO edge](#the-io-edge).
- **A crate boundary needs a reason.**
  A crate exists because something else reuses it, because it keeps a heavy dependency away from the rest, because it is one side of a contract that can be swapped, or because its types travel to a client.
  Code that always changes together stays in one crate.
- **Dependencies follow the town plan.**
  A feature never depends on another feature.
  Logic depends on vocabulary, the edge depends on logic, and nothing depends on the edge except the daemon and the binaries.
- **A contract belongs to who needs it.**
  Review declares the feed, the checkouts and the content as traits of its own.
  An adapter crate implements one of them, and review never names an adapter.
- **A contract holds its errors.**
  Each contract has an error for each thing its caller asks, with a variant for each case the caller decides on.
  The rest of what went wrong is text.
  No error of a contract names `gh`, an HTTP status or a file: a feed that cannot ask is `NotSignedIn`, and not a `GhError`.
- **Wire types are the API's own.**
  An `api` crate holds its own types and shares none with the logic behind it, as `komrade-api-spec` does today.
  The `server` crate of a feature maps between the two, so a change inside review never changes what travels by accident.
- **The app shares types, not logic.**
  The desktop app reaches komrade only through the control plane.
  It names the wire types of a feature, and runs none of the feature's logic.
- **Composition is concrete.**
  A contract with several parts is a trait with associated types, and a facade binds them without type parameters of its own.
  Only a binary names a concrete adapter and builds it.
- **Nothing tunable is hardcoded.**
  A timeout, an interval, a size or a count that someone may want to change is a property of a configuration, with a name and a default.

The workspace rules apply to every crate: Rust edition 2024, native async traits and workspace dependency versions.

## Checks

`cargo xtask` checks the rules of this document that a machine can decide and the compiler cannot see.
`cargo xtask sans-io` runs one check alone, and `just checks` runs them all.
CI runs each check as a job of its own, so a pull request names the check that failed.

| Check | Fails when |
|---|---|
| `sans-io` | [Sans-IO code](#sans-io-code) is async, or it names a runtime, a socket, the file system, a process, a thread, the system clock, the environment or global randomness. |
| `dependencies` | A crate depends on a workspace crate that its row in this document does not list, or its row lists one that it does not depend on. A listed crate that does not exist yet is a plan, and passes. |
| `crate-names` | A crate with an underscore in its name does not start with `komrade_`, its directory does not carry its name, or it is not in the directory of its group. |

A check reads the names in the code, and not what the code does.
The checks cover the crates of the tables under [new crates](#new-crates).
The crates that exist today are not held to them: they were written before these rules, and this plan does not rewrite them.
`komrade-kernel` is the exception: sans-IO crates depend on it, so the `sans-io` check reads it too.

The checks live in `xtask/`, which is tooling and not product code.
They follow the checks of gaslightmq, and start as these three.

The ban on iroh outside `komrade-net` stays a `cargo-deny` rule, as `docs/architecture.md` has it.

### Sans-IO code

A crate whose row does not say "This crate does IO" is sans-IO as a whole.
The `sans-io` check reads its dependencies and every file of its source.

A crate that does IO declares the modules it keeps sans-IO in its `Cargo.toml`:

```toml
[package.metadata.komrade]
sans_io_modules = ["schedule"]
```

The check then reads `src/schedule.rs`, or `src/schedule/mod.rs` and every file below `src/schedule/`, as it reads a sans-IO crate.
A sans-IO module names nothing of its own crate outside the sans-IO modules.

A trait of a sans-IO crate may declare an async method, because a declaration runs nothing.
`komrade_review` declares [its contracts](#the-contracts-of-review) that way.
Nothing else in sans-IO code names a future, and no sans-IO code has an async block.

A value that says a time, such as `updated_at`, is data and may be anywhere.
Asking the system what time it is happens at the edge alone.

## Layers

```mermaid
flowchart BT
  K["Shared kernel<br/>komrade-kernel"]
  CA["Control plane, types<br/>komrade_control_api"]
  L["Logic<br/>komrade_review · komrade_review_diff · komrade_sessions (later)"]
  A["Feature APIs<br/>komrade_review_api · komrade_sessions_api (later)"]
  S["App state<br/>komrade_desktop_state"]
  IO["IO edge<br/>komrade_control_server · komrade_control_client<br/>komrade_review_server · komrade_review_client<br/>komrade_review_feed_poll · komrade_review_github<br/>komrade-github"]
  H["Host<br/>komrade-daemon"]
  B["Applications<br/>komrade · komrade-dev · komrade_desktop"]

  L --> K
  A --> K
  A --> CA
  S --> A
  S --> L
  IO --> L
  IO --> A
  IO --> CA
  H --> IO
  H --> L
  B --> H
  B --> IO
  B --> S
```

An arrow means "depends on".
Every crate below the IO edge is sans-IO.
Of the logic, the app state names `komrade_review_diff` alone.

## New crates

### Control

| Crate | Holds | Depends on |
|---|---|---|
| `komrade_control_api` | The [control plane](control-plane.md) as types that every feature shares: the `Operation` trait, which ties an operation to its feature, its answer and its error, the `RequestError` of a request that is unreadable or not served, the messages of a live stream (snapshot, change, resync), the revision and the ID of a run. It knows no feature. | — |
| `komrade_control_server` | The HTTP and WebSocket plumbing in front of any feature: it reads an operation and writes its answer or its error with the right status, sends the snapshot and the changes of a live state to each client, keeps a backlog for each and sends a resync when one overflows, pings its clients, counts the [followers](control-plane.md#followers) of each feature and tells the feature, and answers `501` for a feature that is not mounted. It declares what a feature gives it to be [mounted](control-plane.md#mounting-a-feature). What it decides about a backlog and a revision is sans-IO code. This crate does IO. | `komrade_control_api` |
| `komrade_control_client` | A client for any feature: `send` takes an operation and returns its answer or its error, each typed by it, and a failure of the transport is a `SendError`, so a caller never takes one for a refusal. It opens and follows a live stream, which ends with a `StreamError` and does not reconnect. It speaks HTTP and WebSocket over a Unix socket. This crate does IO. | `komrade_control_api` |

### Review

| Crate | Holds | Depends on |
|---|---|---|
| `komrade_review` | [Review](../domains/pull-requests.md) as a [state machine](#review-is-a-state-machine): the summaries of the watched repositories, the stacks, the checkouts, the inbox with the reason of every entry, the marks, the content it keeps and which content to fetch ahead. It holds the vocabulary of the district as value objects that only hold valid values, the configuration of review, and [the contracts](#the-contracts-of-review) through which pull requests, checkouts, content and marks reach it, each with its errors. Behind the feature `memory`, it has each contract in memory: a feed that delivers what it is handed, content from a table, and marks that are kept nowhere. | `komrade_review_diff`, `komrade-kernel` |
| `komrade_review_diff` | The [diff](../domains/reviewing.md#diff) as plain functions over text: a patch as files, hunks and lines, [what is new](../domains/reviewing.md#new-since-my-last-review) between the diff at a reviewed commit and the diff at the head, the hash of a file's patch that a viewed mark keeps, and the layout of a hunk as one column or as two. It is a crate of its own because review and the app both use it, and because it reads text that someone else wrote. | — |
| `komrade_review_api` | What review says over the control plane, as types of its own: [every operation](control-plane.md#the-operations-of-review) with its answer and its error, the inbox as [live state](control-plane.md#the-live-state-of-review) with its changes, and the content of a pull request, in which a file travels as its patch and the ranges of its new lines. Its tests fix the JSON of every operation and every message. | `komrade_control_api`, `komrade-kernel` |
| `komrade_review_server` | The edge of review inside a daemon: the one task that owns the state machine and hands it one input at a time, and that carries out what it returns. It follows the feed and the checkouts it is handed, asks the content, reads the marks once and writes them when they change, to the path it is handed. It binds the operations of `komrade_review_api` to inputs and maps review's types to the wire's, publishes every change under the next revision, and gives the control server what it needs to mount review. It tells review the time. This crate does IO. | `komrade_review`, `komrade_review_api`, `komrade_control_server`, `komrade_control_api`, `komrade-kernel` |
| `komrade_review_client` | A typed facade over `komrade_control_client` for review: one method for each operation, and the live stream of the inbox. It re-exports the types of `komrade_review_api` that its methods name. This crate does IO. | `komrade_review_api`, `komrade_control_client`, `komrade_control_api` |
| `komrade_review_feed_poll` | The [feed](../domains/pull-requests.md#the-feed) by polling: it asks `komrade-github` for the open pull requests of one watched repository after the other, and hands review each answer as a delivery. Its schedule is sans-IO code: which repository is next, when, and how long to wait for one that GitHub asked to wait for. It turns what `gh` printed into review's summaries, and what `gh` complained about into the errors of the feed. This crate does IO. | `komrade_review`, `komrade-github`, `komrade-kernel` |
| `komrade_review_github` | The [content](../domains/reviewing.md#content) of a pull request through `komrade-github`: its description, commits, files, checks, threads and timeline, and its diff at a commit. Later, what review writes to GitHub: a review, a comment, a reply, resolving a thread, merging. It is not part of the feed, so it stays when the feed becomes webhooks. This crate does IO. | `komrade_review`, `komrade-github`, `komrade-kernel` |
| `komrade_review_feed_webhook` | Later. The feed from GitHub's webhooks: it keeps the summaries of each watched repository, applies what GitHub tells it and delivers the result, and asks for a repository once to start. This crate does IO. | `komrade_review`, `komrade-kernel` |

### Desktop app

| Crate | Holds | Depends on |
|---|---|---|
| `komrade_desktop_state` | [The app as state](../domains/desktop.md#the-app-as-state): the selection, the arrangement of the inbox with its groups, its recently opened and its search, the panels, focus mode, the command palette, the commands and the keymap, the settings, and the state of the connection. It takes a command or a message of review, and returns what the window shows and which operations to send. It also holds pull requests and content to show without a daemon, as values of the wire types. | `komrade_review_api`, `komrade_review_diff`, `komrade_control_api`, `komrade-kernel` |
| `komrade_desktop` | The binary `komrade_desktop`: the window on `gpui` and `gpui-component`, its elements, its theme, and the dispatch of keys to commands. It runs the tasks that send operations and follow the live stream, and hands what arrives to the state. It reads and writes the settings and the recently opened, at the paths of `komrade-dirs`. It decides nothing that the state can decide. This crate does IO. | `komrade_desktop_state`, `komrade_review_client`, `komrade_control_client`, `komrade-dirs`, `komrade-logging` |

### Sessions, later

| Crate | Holds | Depends on |
|---|---|---|
| `komrade_sessions` | The [fleet view](../domains/fleet.md#fleet-view) as a state machine: it takes the report of each machine and whether the machine answers, and holds the merged view under a revision. | `komrade-kernel` |
| `komrade_sessions_api` | What the fleet says over the control plane: the operations on sessions and machines, and the fleet view as live state. | `komrade_control_api`, `komrade-kernel` |
| `komrade_sessions_server` | The edge of the fleet view inside a daemon: it reads its own machine through `komrade-machine`, the other machines through the mesh, and mounts the feature. This crate does IO. | `komrade_sessions`, `komrade_sessions_api`, `komrade_control_server`, `komrade_control_api`, `komrade-machine`, `komrade-net`, `komrade-kernel` |
| `komrade_sessions_client` | A typed facade over `komrade_control_client` for the fleet. This crate does IO. | `komrade_sessions_api`, `komrade_control_client`, `komrade_control_api` |

These four replace `komrade-api-spec`, `komrade-api-server` and `komrade-api-client`.
Their tables are a sketch: the fleet's own design decides what is in them.

## Existing crates

The design leans on these crates as they are.
Each does IO, and none is rewritten.

| Crate | Its part in this design | What changes |
|---|---|---|
| `komrade-kernel` | The shared kernel. | It gains the `Repository`, next to the `SessionId`. |
| `komrade-github` | GitHub through the `gh` CLI. It is the only crate that runs `gh`. | It learns to ask for a repository by its name (`gh … -R owner/name`) instead of from inside a worktree, and to read what content needs. Its own cache of pull requests goes when the overview [stops carrying them](control-plane.md#sessions-later). |
| `komrade-git` | Git operations. | It reads the URL of a clone's remote, for the repository of a worktree. |
| `komrade-machine` | Sessions and worktrees of one machine. | Its workspace says the repository of each worktree. |
| `komrade-session`, `komrade-pty`, `komrade-tmux` | The session domain and tmux. | Nothing. |
| `komrade-net`, `komrade-protocol` | The mesh, and what machines say on it. | Nothing for review. The fleet's own work adds the report of a machine. |
| `komrade-dirs` | komrade's directories. | It names the file of the marks, and the files of the app. |
| `komrade-daemon` | The host. It mounts features and fills review's checkouts from the fleet. | It serves the control plane on its Unix socket and mounts review. It turns its worktrees and sessions into checkouts each time they change, and keeps them current while review has a follower, as if someone read the overview. It stops serving the console. |
| `komrade` | The binary. | `komrade daemon` builds the polling feed, the content and review's configuration, and hands them to the daemon. |
| `komrade-dev` | The development daemon. | It builds review over the contracts in memory, with seeded pull requests. |
| `komrade-session-picker`, `komrade-menubar` | The picker and the menu bar item. | Nothing until the [sessions feature](control-plane.md#sessions-later). Then they follow live streams, and the picker reads pull requests from review. |
| `komrade-api-spec`, `komrade-api-server`, `komrade-api-client` | Today's API of sessions. | Replaced by the sessions feature, and removed. |
| `komrade-console` | The web console. | [Removed](../plan.md#5-remove-komrade-console). |

`komrade-daemon` depends on `komrade_control_server`, `komrade_review` and `komrade_review_server` for its part.
`komrade` adds `komrade_review_feed_poll` and `komrade_review_github`.

## Review is a state machine

`komrade_review` holds review as one value with one entry point.

```rust
impl Review {
    pub fn handle(&mut self, input: Input, now: Instant) -> Outputs;
}
```

The sketch shows the shape of the interface, not its final names.
`Instant` is a moment in UTC that the caller hands in.

| Input | Comes from |
|---|---|
| `CheckoutsChanged` | The checkouts: the whole set. |
| `Delivered`, `FeedFailed` | The feed: one repository. |
| `FollowersChanged` | The control server. |
| `MarksLoaded` | The file of the marks, once. |
| `ContentArrived`, `ContentFailed` | The content. |
| An operation | A client, through the control plane. |

| Output | The edge does |
|---|---|
| `Watch` | Hands the feed the watched repositories, or tells it to rest. |
| `AskNow` | Asks the feed for a repository at once. |
| `Fetch` | Asks the content for a pull request at a commit. |
| `Publish` | Sends a change to the followers, under the next revision. |
| `Answer` | Answers the operation it belongs to. |
| `StoreMarks` | Writes the marks. |

- **A call never waits.**
  `handle` returns at once, with everything that follows from the input.
- **An operation is answered by an output**, which may come with a later input.
  `get-content` for content that is not there returns a `Fetch`, and its `Answer` comes out when `ContentArrived` goes in.
- **Review sets no timer.**
  When to ask GitHub is a matter of the feed.
  Review reads the time for what it remembers: when a repository was last current, and when a mark may go.
- **The same inputs give the same outputs.**
  A test hands in deliveries and checkouts, and compares the inbox that comes out.

`komrade_review_diff` is plain functions and holds no state.
`komrade_desktop_state` has the same shape as review: [the app is state and a shell](#the-app-is-state-and-a-shell).

## The contracts of review

`komrade_review` declares what it needs from outside as traits, and holds the errors of each.

| Contract | Review asks | Filled by |
|---|---|---|
| `PullRequestFeed` | Follow these repositories. Rest, or work. Ask for this repository now. The next delivery or failure. | `komrade_review_feed_poll`, later `komrade_review_feed_webhook`. In memory for tests and `komrade-dev`. |
| `Checkouts` | The next set of checkouts. | `komrade-daemon`, from the fleet. |
| `PullRequestContent` | The content of a pull request at a commit. The diff of a pull request at a commit. | `komrade_review_github`. |
| `ReviewActions` | Later: send a review, a comment or a reply, resolve a thread, merge. | `komrade_review_github`. |
| `MarkStore` | Load the marks. Store the marks. | `komrade_review_server`, in `review.toml`. |

- **A contract is a signature without logic.**
  Its methods are async, and `komrade_review` runs none of them: `komrade_review_server` does.
- **An implementation returns only the errors of its contract.**
  The feed fails with a `FeedError`, whatever stood in its way: `NotSignedIn`, `NotFound`, `AskedToWait` with a time, or `Unreachable` with a reason.
- **The contracts are one context.**
  `komrade_review_server` takes them as one trait with an associated type for each, and its facade is concrete.
  A binary writes that context and picks each part.

Swapping the feed is one line of that context, in the binary.
Nothing in `komrade_review`, the API or the app names a feed.

## The IO edge

The crates that do IO are async, and run on Tokio.

| Crate | The IO it does |
|---|---|
| `komrade_control_server` | HTTP and WebSocket, on the listener it is handed. |
| `komrade_control_client` | HTTP and WebSocket, over a Unix socket. |
| `komrade_review_server` | One task, its channels, the system clock and the file of the marks. |
| `komrade_review_client` | Nothing of its own: it calls `komrade_control_client`. |
| `komrade_review_feed_poll` | Timers, and `gh` through `komrade-github`. |
| `komrade_review_github` | `gh` through `komrade-github`. |
| `komrade-github` | The `gh` process. |
| `komrade_desktop` | The window, the keys, timers, and files of its own. |

- **The edge waits, and a sans-IO crate decides.**
  A task in the edge waits for a channel, a timer or a process.
  Then it calls a state machine with what happened.
  That call never waits, so it runs inside the task.
- **`gh` runs on the blocking pool.**
  `komrade-github` is a blocking crate and stays one.
  An adapter that calls it does so on Tokio's blocking pool, and never on the task of review.
- **The edge exists once.**
  A sans-IO crate has no blocking or async side, so it needs no second variant.

## The app is state and a shell

`komrade_desktop_state` is to the app what `komrade_review` is to the daemon.

```rust
impl Desktop {
    pub fn handle(&mut self, input: Input) -> Effects;
    pub fn view(&self) -> View<'_>;
}
```

The sketch shows the shape of the interface, not its final names.

| Input | Comes from |
|---|---|
| A command | A key, a click or an entry of the palette. |
| A message of review | The live stream. |
| An answer or an error | An operation that the app sent. |
| The connection changed | The task that follows the stream. |

| Effect | The shell does |
|---|---|
| Send an operation | Sends it through `komrade_review_client`, and hands the answer back. |
| Open the stream again | Opens a new stream, with a wait between two tries. |
| Store the settings or the recently opened | Writes the file. |
| Open a page | Opens a pull request on GitHub in the browser. |

`view` is what the window shows now: the rows of the inbox with their indent and their icons, the strip, the files, the lines of the diff in the layout that was asked for, the entries of the palette, the hints.
`komrade_desktop` draws it with gpui and holds nothing else worth testing.

- **A key becomes a command in the shell, and a command becomes a change in the state.**
  The keymap is data of the state, so a test asks what `J` does in focus mode.
- **The state names the wire types of review.**
  It depends on `komrade_review_api` for them, and not on `komrade_review_client`, which does IO.
- **The app works without a daemon.**
  `komrade_desktop --fixtures` hands the state the pull requests it holds itself, as if a stream had brought them.

## The workspace

```text
komrade/                              # bin `komrade`: the CLI and `komrade daemon`
komrade-dev/                          # bin `komrade-dev`
komrade-menubar/                      # bin `komrade-menubar`
komrade_desktop/                      # bin `komrade_desktop`: the gpui app
xtask/                                # the checks
crates/
├── komrade_control/
│   ├── komrade_control_api/
│   ├── komrade_control_server/
│   └── komrade_control_client/
├── komrade_review/
│   ├── komrade_review/
│   ├── komrade_review_diff/
│   ├── komrade_review_api/
│   ├── komrade_review_server/
│   ├── komrade_review_client/
│   ├── komrade_review_feed_poll/
│   └── komrade_review_github/
│   # later: komrade_review_feed_webhook/
├── komrade_desktop_state/
├── komrade_sessions/                 # later
│   ├── komrade_sessions/
│   ├── komrade_sessions_api/
│   ├── komrade_sessions_server/
│   └── komrade_sessions_client/
└── komrade-*/                        # the crates that exist today
```

The workspace lists the groups next to `crates/*`: `"crates/komrade_control/*"`, `"crates/komrade_review/*"`.
A group directory has no `Cargo.toml`.
The first step that adds one checks with `cargo metadata` that `crates/*` skips it, and lists the existing crates one by one if it does not.

`komrade_desktop_state` is no group: it is one crate, and its directory is its name.
It is under `crates/` because it is a library, as every deliverable is at the top level.

## Where this differs from the epic

The epic decided a layout.
The sans-IO rule and the fleet change it in these places:

| The epic | This document | Why |
|---|---|---|
| `komrade_review` holds the cache, the stacks and the feed port. | It also holds the checkouts, the inbox, the marks and the content, as one state machine. | The join of pull requests with sessions is logic, so it belongs in a sans-IO crate, and one stream then brings rows that are complete. |
| The app joins sessions with pull requests. | Review does, through its `Checkouts` contract, which the daemon fills. | The same, and review then knows which repositories to watch. |
| No crate for the diff. | `komrade_review_diff`. | Review and the app both need it, and neither should hold the other's logic. |
| The feed is the only way to GitHub. | `komrade_review_github` fills two more contracts: the content, and later the actions. | The heavy data and the writes stay on `gh` when the feed becomes webhooks. |
| `komrade_desktop` is the app. | `komrade_desktop_state` holds what the app decides, and `komrade_desktop` draws. | What the app decides is tested without a window. |
| The app depends on `komrade_review_client` alone. | `komrade_desktop_state` depends on `komrade_review_api`. | A sans-IO crate cannot depend on a crate that does IO. `komrade_desktop` still reaches the daemon through the client alone. |
| `komrade_sessions_api`, `_server`, `_client`. | Also `komrade_sessions`, for the fleet view. | Merging the reports of several machines is logic. |
| The control plane is served by the daemon. | On its Unix socket alone. | Review acts on GitHub as me, and the TCP listener lets anyone on the machine in. |
| — | `xtask`, with three checks. | A rule that nothing checks does not hold. |
