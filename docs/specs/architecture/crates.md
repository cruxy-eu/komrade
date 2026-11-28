# Crate layout

The PR review app adds a set of small crates to the workspace.
Each one holds one district of the [town plan](../townplan/README.md), or one side of a contract between two.
This document describes the target layout: the new crates, the existing crates they lean on, and the rules between them.
The [plan](../plan.md) says in which order they arrive.

## Names

A new crate is named with underscores, never hyphens, and its name starts with `komrade_`.
The name in `Cargo.toml`, the directory and the path in code are then one string, so one search finds all three.
The crates of one group share a directory, and every directory carries the full name of its crate: `crates/komrade_review/komrade_review_api` holds `komrade_review_api`.

The 31 crates that exist today keep their hyphenated names and their place.
No new crate gets such a name: the [`crate-names` check](#checks) knows those 31 by a list, and the list can only shrink.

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
  Review declares the feed, the checkouts, the content and its stores as traits of its own.
  An adapter crate implements one of them, and review never names an adapter.
- **A contract holds its errors.**
  Each contract has an error for each thing its caller asks, with a variant for each case the caller decides on.
  The rest of what went wrong is text.
  No error of a contract names a forge, an HTTP status or a file: a feed that cannot ask is `NotSignedIn`, and not a `GitHubError`.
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
| `crate-names` | A crate's name does not start with `komrade_`, is not in snake case, or is not the name of its directory. The only crates it lets pass are the 31 hyphenated ones that exist today, which it holds as a fixed list. A name on the list that is no crate any more fails too, so the list only shrinks. |

A check reads the names in the code, and not what the code does.
`crate-names` binds every crate of the workspace.
`sans-io` and `dependencies` cover the crates of the tables under [new crates](#new-crates).
The crates that exist today are not held to those two: they were written before these rules, and this plan does not rewrite them.
`komrade-kernel` is the exception: sans-IO crates depend on it, so the `sans-io` check reads it too.

No check has an exception for one crate.
Code that needs an async body is not sans-IO, and lives in a crate whose row says so.

The checks live in `xtask/`, which is tooling and not product code.
They follow the checks of gaslightmq, and start as these three.

That only `komrade-net` names iroh is a rule for `cargo-deny`, and belongs to the [fleet's work](fleet.md#what-is-still-to-build).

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
  S["App state<br/>komrade_hq_state"]
  IO["IO edge<br/>komrade_control_server · komrade_control_client<br/>komrade_review_server · komrade_review_client<br/>komrade_review_github · komrade_review_forgejo (later) · komrade_review_git<br/>komrade_review_files · komrade_review_memory · komrade-github · komrade-git"]
  H["Host<br/>komrade-daemon"]
  B["Applications<br/>komrade · komrade-dev · komrade_hq"]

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
| `komrade_review` | [Review](../domains/pull-requests.md) as a [state machine](#review-is-a-state-machine): the summaries of the watched repositories, the stacks, the checkouts, the summaries of the [local changes](../domains/pull-requests.md#local-change), the inbox with the reason of every entry, the marks, the content it keeps and which content to fetch ahead, and my [reviews](../domains/reviewing.md#reviews): drafts, threads with their anchors, verdicts and local reviews. It holds the vocabulary of the district as value objects that only hold valid values, in words that name no forge, the configuration of review, and [the contracts](#the-contracts-of-review) through which forges, checkouts, local changes, marks and reviews reach it, each with its errors. It knows which hosts have a forge, and nothing of their kind. | `komrade_review_diff`, `komrade-kernel` |
| `komrade_review_diff` | The [diff](../domains/reviewing.md#diff) as plain functions over text: a patch as files, hunks and lines, [what is new](../domains/reviewing.md#new-since-my-last-review) between the diff at a reviewed commit and the diff at the head, the hash of a file's patch that a viewed mark keeps, the hash of a whole diff, [where a thread sits](../domains/reviewing.md#where-a-thread-sits) in a new diff given its anchor, and the layout of a hunk as one column or as two. It is a crate of its own because review and the app both use it, and because it reads text that someone else wrote. It does not know whether a forge or git wrote a patch. | — |
| `komrade_review_api` | What review says over the control plane, as types of its own: [every operation](control-plane.md#the-operations-of-review) with its answer and its error, the inbox as [live state](control-plane.md#the-live-state-of-review) with its changes, and the content of an entry, in which a file travels as its patch and the ranges of its new lines, with its threads and my draft. Its tests fix the JSON of every operation and every message. | `komrade_control_api`, `komrade-kernel` |
| `komrade_review_server` | The edge of review inside a daemon: the one task that owns the state machine and hands it one input at a time, and that carries out what it returns. It is handed the forges of its machine, and finds the one of a repository by its host. It follows each forge's feed, the checkouts and the local changes, asks a forge or the local changes for content, hands a forge what I write to it, and loads and stores the marks and the reviews through the stores it is handed. It binds the operations of `komrade_review_api` to inputs and maps review's types to the wire's, publishes every change under the next revision, and gives the control server what it needs to mount review. It tells review the time. It reads and writes no file itself. This crate does IO. | `komrade_review`, `komrade_review_api`, `komrade_control_server`, `komrade_control_api`, `komrade-kernel` |
| `komrade_review_client` | A typed facade over `komrade_control_client` for review: one method for each operation, and the live stream of the inbox. It re-exports the types of `komrade_review_api` that its methods name. This crate does IO. | `komrade_review_api`, `komrade_control_client`, `komrade_control_api` |
| `komrade_review_files` | The stores of review on files: the marks in `review.toml`, and [the reviews](../domains/reviewing.md#where-reviews-are-kept) in `reviews/`, one file for each branch with local reviews and one for each pull request with a draft, each local review with the diff it was made on. It is handed the two paths. It knows no forge, and nothing it writes is ever read by an adapter of one. This crate does IO. | `komrade_review`, `komrade-kernel` |
| `komrade_review_memory` | The [contracts of review](#the-contracts-of-review) in memory, for tests and for the steps that run over fake data: a forge that delivers the pull requests and the content it is handed, takes reviews into a list, or rests, checkouts and local changes from a list, and marks and reviews that are kept nowhere. An implementation of an async contract has an async body, so this code cannot sit in `komrade_review`: it is a crate of its own, and it is not sans-IO, although it touches nothing outside its process. This crate does IO. | `komrade_review`, `komrade-kernel` |
| `komrade_review_github` | GitHub as a [forge](../domains/pull-requests.md#forges) of review. It fills the three contracts of a forge for `github.com`: the [feed](../domains/pull-requests.md#the-feed), which polls one watched repository after the other and later listens to webhooks, the [content](../domains/reviewing.md#content) of a pull request with its diff at a commit, and later what review writes: a review, a reply, resolving a thread, merging. It reaches GitHub through `komrade-github` alone: it runs no `gh` and opens no connection. It turns what GitHub says into review's words, and what GitHub refuses into the errors of the contracts. What only GitHub does is here: it says that a pull request of my own login takes no verdict. The schedule of its polling is sans-IO code: which repository is next, when, and how long to wait for one that GitHub asked to wait for. This crate does IO. | `komrade_review`, `komrade-github`, `komrade-kernel` |
| `komrade_review_forgejo` | Later. Forgejo as a forge of review: the same three contracts for each Forgejo host of `[review.forges]`, over Forgejo's API, with the token the configuration names. Whether its feed polls or takes webhooks is its own choice. This crate does IO. | `komrade_review`, `komrade-kernel` |
| `komrade_review_git` | The [local changes](../domains/pull-requests.md#local-change) of the checkouts of its own machine, through `komrade-git`: for each checkout it is handed, the base, the head commit, the commits ahead and unpushed, whether something is uncommitted, and the hash of the diff, taken again at an interval, and the diff of one checkout against its base as patches. It resolves the base of a checkout that names none to the default branch of its clone. It knows no pull request and never asks a forge. This crate does IO. | `komrade_review`, `komrade-git`, `komrade-kernel` |

Each forge has one adapter, and each adapter has one way to its forge:

| Adapter | Forge | Reaches it through | Fills |
|---|---|---|---|
| `komrade_review_github` | GitHub, `github.com` | `komrade-github`, which is where GitHub lives in komrade. | `PullRequestFeed`, `PullRequestContent`, `ReviewActions` |
| `komrade_review_forgejo`, later | A Forgejo, by its host | Forgejo's API, over HTTP, from the adapter itself. | The same three. |
| `komrade_review_memory` | None | Nothing: it holds what a test hands it. | The same three. |

### HQ

| Crate | Holds | Depends on |
|---|---|---|
| `komrade_hq_state` | [The app as state](../domains/hq.md#the-app-as-state): the selection, the arrangement of the inbox with its groups, its recently opened and its search, the panels, focus mode, the command palette, the commands and the keymap, the settings, and the state of the connection. It takes a command or a message of review, and returns what the window shows and which operations to send. It also holds pull requests and content to show without a daemon, as values of the wire types. | `komrade_review_api`, `komrade_review_diff`, `komrade_control_api`, `komrade-kernel` |
| `komrade_hq` | The binary `komrade_hq`: the window on `gpui` and `gpui-component`, its elements, its theme, and the dispatch of keys to commands. It runs the tasks that send operations and follow the live stream, and hands what arrives to the state. It reads and writes the settings and the recently opened, at the paths of `komrade-dirs`. It decides nothing that the state can decide. This crate does IO. | `komrade_hq_state`, `komrade_review_client`, `komrade_control_client`, `komrade-dirs`, `komrade-logging` |

### Sessions, later

| Crate | Holds | Depends on |
|---|---|---|
| `komrade_sessions` | The [fleet view](../domains/fleet.md#fleet-view) as a state machine: it takes the report of each machine and whether the machine answers, and holds the merged view under a revision. | `komrade-kernel` |
| `komrade_sessions_api` | What the fleet says over the control plane: the operations on sessions and machines, and the fleet view as live state. | `komrade_control_api`, `komrade-kernel` |
| `komrade_sessions_server` | The edge of the fleet view inside a daemon: it reads its own machine through `komrade-machine`, the other machines through the mesh, and mounts the feature. This crate does IO. | `komrade_sessions`, `komrade_sessions_api`, `komrade_control_server`, `komrade_control_api`, `komrade-machine`, `komrade-net`, `komrade-kernel` |
| `komrade_sessions_client` | A typed facade over `komrade_control_client` for the fleet. This crate does IO. | `komrade_sessions_api`, `komrade_control_client`, `komrade_control_api` |

These four stand next to `komrade-api-spec`, `komrade-api-server` and `komrade-api-client`, and replace none of them.
Their tables are a sketch: the fleet's own design decides what is in them.

## Existing crates

The crates that exist today fall into three groups: the ones this design stands on, the two it drops, and the ones that wait for the agent software factory.

### Sessions in tmux, and what they stand on

These crates are the design's ground: sessions in tmux, the fleet, and the daemon.
Each does IO, none is rewritten, and none is held to the [checks](#checks) except `komrade-kernel`.
The last column says what the PR review app changes in them; "nothing" means that no step of the plan touches the crate.

| Crate | Holds | What changes |
|---|---|---|
| `komrade` | The binary: the CLI, and `komrade daemon`, which builds the real parts and runs `komrade-daemon`. | `komrade daemon` also builds the adapter of each forge of the machine, the local changes, the stores on files and review's configuration, and hands them to the daemon. It loses `--console`. |
| `komrade-dev` | The development daemon: the same daemon over seeded sessions. | It builds review over `komrade_review_memory`, with seeded pull requests. |
| `komrade-menubar` | The macOS menu bar item: whether the daemon is active, and what it polls. | Nothing. |
| `komrade-daemon` | The host: everything a daemon embeds, assembled from injected parts, the overview and its refresher, the services, health. | It serves the control plane on its Unix socket, mounts review, and holds the adapter that turns its worktrees and sessions into [checkouts](../domains/pull-requests.md#checkout). It stops serving the console. |
| `komrade-machine` | The application layer of one machine: starting, opening, listing and removing sessions, worktrees, branch naming, configuration, and the workspace that finds worktrees in the projects. | Nothing. |
| `komrade-session` | The session domain: `Session`, matching, the `SessionStore` port and the registry on disk. | Nothing. |
| `komrade-pty` | The process of a session as a contract: `PtyBackend`, `Pty`, `PtyName`. | Nothing. |
| `komrade-tmux` | tmux: the commands, `TmuxPtyBackend`, windows. | It loses the two error variants of layouts, with [`komrade-tmux-layout`](#dropped). |
| `komrade-git` | Git behind a contract: `GitBackend`, with gitoxide. It is the only crate that reads a repository. | It gains what the checkouts and the local changes need: the URL of a clone's remote, its default branch, the merge base of two commits, counting commits, and the diff between a commit and the work tree as patches, with the files git does not ignore. What it has stays as it is. |
| `komrade-check-git` | The git checks that report the state of a session. | Nothing. |
| `komrade-session-picker` | `komrade session pick`. | Nothing. |
| `komrade-github` | GitHub: the one crate where GitHub lives in komrade. The pull requests of a worktree's clone, the cache the overview reads, merging. How it reaches GitHub is its own matter: today through the `gh` CLI, which no other crate runs. | It gains what GitHub's adapter asks of it: the open pull requests of a repository by its name, the content of a pull request, and later taking a review. What it has stays as it is. |
| `komrade-net` | The mesh, and the only crate that knows iroh. | Nothing. |
| `komrade-protocol` | What machines say to each other, as bytes. | Nothing. The fleet's own work adds the report of a machine. |
| `komrade-api-spec`, `komrade-api-server`, `komrade-api-client` | Today's API between the daemon and the CLI, the picker and the menu bar item. | Nothing. The control plane is served next to it. |
| `komrade-kernel` | The shared kernel: `SessionId`. | It gains the `Repository`. |
| `komrade-dirs` | komrade's directories. | It names the file of the marks, the directory of the reviews, and the files of the app. |
| `komrade-logging` | The setup of logging. | Nothing. |

`komrade-daemon` depends on `komrade_control_server`, `komrade_review`, `komrade_review_server` and `komrade-git` for its part.
`komrade` adds `komrade_review_github`, `komrade_review_git` and `komrade_review_files`, and later `komrade_review_forgejo`.
`komrade-dev` adds `komrade_review_memory`.

- **The picker's path is not touched.**
  `komrade-session-picker`, the overview in `komrade-daemon`, the workspace in `komrade-machine`, the cache in `komrade-github` and the menu bar item's switch for polling GitHub stay exactly as they are.
- **Two things ask GitHub for pull requests, and that is accepted.**
  The overview asks from inside a worktree, for the picker.
  GitHub's adapter asks by repository, for the app, and only while the app is open.
  Both go through `komrade-github`.

### Dropped

| Crate | Why | What goes with it |
|---|---|---|
| `komrade-console` | The desktop app is the UI. | `--console`, the `embed-console` feature, `KOMRADE_ASSETS`, the bundle in `komrade-daemon`, the `dioxus` dependency, and the console recipes of the `justfile`. Nothing depends on the crate. |
| `komrade-tmux-layout` | Nothing applies a layout: starting a session does not read one. | The two error variants in `komrade-tmux` that name it, the `layout` and `layout_file` keys of `[tmux]`, which are read and then ignored, the dependency of `komrade` on it, and `examples/layout-*`. How sessions start does not change. |

The [plan](../plan.md#5-remove-the-dropped-crates) removes them.

### Future: the agent software factory

`komrade-factory`, `komrade-orchestrator`, `komrade-agent`, `komrade-issue`, `komrade-workflow`, `komrade-store-sqlite`, `komrade-counter`, `kibernetika-apimachinery` and `kibernetika-controller-runtime` stay in the repository for the [agent software factory](../README.md#future-the-agent-software-factory).
Nothing in this design builds on them, and no new crate depends on one.
`komrade-daemon`, `komrade` and `komrade-dev` depend on them today, and that stays as it is.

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
| `Delivered`, `FeedFailed` | The feed of a forge: one repository. |
| `FollowersChanged` | The control server. |
| `MarksLoaded`, `ReviewsLoaded` | The stores, once. |
| `ContentArrived`, `ContentFailed` | The content, from a forge or from a checkout. |
| `LocalChangesChanged` | The local changes: the summary of each checkout that was asked about. |
| `ForgeTook`, `ForgeRefused` | A forge, about something review handed it. |
| An operation | A client, through the control plane. |

| Output | The edge does |
|---|---|
| `Watch` | Hands each forge the watched repositories that live there, or tells it to rest. |
| `AskNow` | Asks the feed of a repository's forge for it at once. |
| `Fetch` | Asks the forge of a pull request for its content at a commit. |
| `WatchCheckouts` | Hands the local changes the checkouts to summarize: the ones without a pull request, each with the base it was started from. |
| `ReadDiff` | Asks the local changes for the diff of one checkout. |
| `Hand` | Hands the forge of a pull request a review, a reply, the resolving of a thread or a merge. Never for a local change. |
| `Publish` | Sends a change to the followers, under the next revision. |
| `Answer` | Answers the operation it belongs to. |
| `StoreMarks`, `StoreReviews` | Writes the marks, or the reviews of one branch or pull request. |

- **A call never waits.**
  `handle` returns at once, with everything that follows from the input.
- **An operation is answered by an output**, which may come with a later input.
  `get-content` for content that is not there returns a `Fetch`, and its `Answer` comes out when `ContentArrived` goes in.
- **Review sets no timer.**
  When to ask a forge is a matter of its adapter.
  Review reads the time for what it remembers: when a repository was last current, and when a mark may go.
- **Review names a repository, and the edge finds its forge.**
  An output that concerns a forge carries the repository, whose host says which forge it is.
  Review knows which hosts have one, so it never asks for a repository that nobody can answer for.
- **A local review produces no output for a forge.**
  Finishing one returns a `StoreReviews` and a `Publish`, and nothing else.
  No path through `handle` turns a local review into a `Hand`.
- **The same inputs give the same outputs.**
  A test hands in deliveries and checkouts, and compares the inbox that comes out.

`komrade_review_diff` is plain functions and holds no state.
`komrade_hq_state` has the same shape as review: [the app is state and a shell](#the-app-is-state-and-a-shell).

## The contracts of review

`komrade_review` declares what it needs from outside as traits, and holds the errors of each.

| Contract | Review asks | Filled by |
|---|---|---|
| `PullRequestFeed` | Follow these repositories. Rest, or work. Ask for this repository now. The next delivery or failure. | The adapter of each forge: `komrade_review_github`, later `komrade_review_forgejo`. |
| `PullRequestContent` | The content of a pull request at a commit, with what the forge allows me on it. The diff of a pull request at a commit. | The adapter of each forge. |
| `ReviewActions` | Take this review. Take this reply. Resolve this thread. Merge. | The adapter of each forge. |
| `Checkouts` | The next set of checkouts. | `komrade-daemon`, from the fleet. |
| `LocalChanges` | Summarize these checkouts from now on. The next summaries. The diff of this checkout against its base. | `komrade_review_git` for the checkouts of the daemon's own machine. Later, an adapter in `komrade-daemon` that asks the mesh for the others. |
| `MarkStore` | Load the marks. Store the marks. | `komrade_review_files`, in `review.toml`. |
| `ReviewStore` | Load the reviews. Store the reviews of this branch, or of this pull request. Drop them. | `komrade_review_files`, in `reviews/`. |

- **A contract is a signature without logic.**
  Its methods are async, and `komrade_review` runs none of them: `komrade_review_server` does.
- **An implementation returns only the errors of its contract.**
  The feed fails with a `FeedError`, whatever stood in its way: `NotSignedIn`, `NotFound`, `AskedToWait` with a time, or `Unreachable` with a reason.
  An action that a forge does not take fails with `Refused` and a reason, and no variant says which forge or which of its rules.
- **A forge is one value that fills three contracts.**
  The first three belong together: one adapter fills them for one kind of forge.
  Whether its feed polls or listens is inside it.
- **The forges of a machine are a closed set.**
  The binary writes it: one variant for each forge crate of its build, GitHub's always and one for each host of `[review.forges]`.
  `komrade_review_server` is handed the set and finds a forge by the host of a repository.
  No type parameter and no trait object names a forge anywhere else.
- **Every contract has an implementation in memory**, in `komrade_review_memory`.
  Tests, `komrade-dev` and the first steps of the plan run review over it.
- **The contracts are one context.**
  `komrade_review_server` takes them as one trait with an associated type for each, and its facade is concrete.
  A binary writes that context and picks each part.

Adding a forge is a crate and one variant, in the binary.
Nothing in `komrade_review`, the API or the app names a forge.

### Two sources of a diff

A diff reaches review from one of two places, and leaves it in one form.

| Source | Contract | Adapter | Reads |
|---|---|---|---|
| A pull request | `PullRequestContent` | The adapter of its forge | The forge: GitHub through `komrade-github`, Forgejo through its API. |
| A checkout without a pull request | `LocalChanges` | `komrade_review_git` | The checkout, through `komrade-git`. |

Both hand review files with patches in the unified format.
`komrade_review` keeps them as content, `komrade_review_diff` parses them and works out what is new, `komrade_review_api` carries them, and the app lays them out.
None of the four knows which source a patch came from.

The contract `LocalChanges` names a checkout by its machine and its worktree, so it holds for a checkout on any machine.
`komrade_review_git` serves the machine it runs on.
For another machine, the daemon fills the contract with an adapter that asks that machine over the mesh, where the same crate reads the worktree.

## The IO edge

The crates that do IO are async, and run on Tokio.

| Crate | The IO it does |
|---|---|
| `komrade_control_server` | HTTP and WebSocket, on the listener it is handed. |
| `komrade_control_client` | HTTP and WebSocket, over a Unix socket. |
| `komrade_review_server` | One task, its channels and the system clock. |
| `komrade_review_files` | The file of the marks, and the files of the reviews. |
| `komrade_review_client` | Nothing of its own: it calls `komrade_control_client`. |
| `komrade_review_github` | Timers, and GitHub through `komrade-github`. |
| `komrade_review_forgejo`, later | Timers, and HTTP to a Forgejo. |
| `komrade_review_git` | Timers, and the repositories of the checkouts through `komrade-git`. |
| `komrade_review_memory` | None outside its process: it awaits its own channels. |
| `komrade-github` | GitHub. How it reaches it is its own matter: today the `gh` process. |
| `komrade_hq` | The window, the keys, timers, and files of its own. |

- **The edge waits, and a sans-IO crate decides.**
  A task in the edge waits for a channel, a timer or a process.
  Then it calls a state machine with what happened.
  That call never waits, so it runs inside the task.
- **GitHub and git are asked on the blocking pool.**
  `komrade-github` and `komrade-git` are blocking crates and stay so.
  An adapter that calls one does so on Tokio's blocking pool, and never on the task of review.
- **The edge exists once.**
  A sans-IO crate has no blocking or async side, so it needs no second variant.

## The app is state and a shell

`komrade_hq_state` is to the app what `komrade_review` is to the daemon.

```rust
impl Hq {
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
| Open a page | Opens a pull request on its forge in the browser. |

`view` is what the window shows now: the rows of the inbox with their indent and their icons, the strip, the files, the lines of the diff in the layout that was asked for, the entries of the palette, the hints.
`komrade_hq` draws it with gpui and holds nothing else worth testing.

- **A key becomes a command in the shell, and a command becomes a change in the state.**
  The keymap is data of the state, so a test asks what `J` does in focus mode.
- **The state names the wire types of review.**
  It depends on `komrade_review_api` for them, and not on `komrade_review_client`, which does IO.
- **The app works without a daemon.**
  `komrade_hq --fixtures` hands the state the pull requests it holds itself, as if a stream had brought them.

## The workspace

```text
komrade/                              # bin `komrade`: the CLI and `komrade daemon`
komrade-dev/                          # bin `komrade-dev`
komrade-menubar/                      # bin `komrade-menubar`
komrade_hq/                      # bin `komrade_hq`: the gpui app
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
│   ├── komrade_review_files/
│   ├── komrade_review_github/
│   ├── komrade_review_git/
│   └── komrade_review_memory/
│   # later: komrade_review_forgejo/
├── komrade_hq_state/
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

`komrade_hq_state` is no group: it is one crate, and its directory is its name.
It is under `crates/` because it is a library, as every deliverable is at the top level.

## Where this differs from the epic

The epic decided a layout.
The sans-IO rule and the fleet change it in these places:

| The epic | This document | Why |
|---|---|---|
| `komrade_review` holds the cache, the stacks and the feed port. | It also holds the checkouts, the inbox, the marks and the content, as one state machine. | The join of pull requests with sessions is logic, so it belongs in a sans-IO crate, and one stream then brings rows that are complete. |
| The app joins sessions with pull requests. | Review does, through its `Checkouts` contract, which the daemon fills. | The same, and review then knows which repositories to watch. |
| No crate for the diff. | `komrade_review_diff`. | Review and the app both need it, and neither should hold the other's logic. |
| — | `komrade_review_memory` holds the contracts of review in memory. | They have async bodies, so they cannot be in the sans-IO `komrade_review`, and no check makes an exception. |
| Every diff comes from GitHub. | `komrade_review_git` fills a contract `LocalChanges`: a checkout without a pull request is listed, and its diff is read through `komrade-git`. | Tom: "if there is no PR yet, I should be able to view the diff from a local checkout." |
| `komrade_review_feed_poll`, later `komrade_review_feed_webhook`: the feed is swapped. | One adapter crate for each forge, `komrade_review_github` now and `komrade_review_forgejo` later. Each fills the feed, the content and the actions for its forge, and polling or webhooks is a detail inside it. | Tom runs a Forgejo too, so review is generic over forges, and a forge is asked in one place. |
| The feed polls `gh` through `komrade-github`. | GitHub's adapter reaches GitHub through `komrade-github` alone, and no adapter runs `gh`. | Tom: "github goes via komrade_github crate, not gh". |
| Reviews go to GitHub. | A review of a pull request goes to its forge. A review of a local change is a local review: `komrade_review` keeps it, and `komrade_review_files` writes it to `reviews/`. | Tom: "the reviews have to stay local, not go to github." |
| The marks are the only file. | `komrade_review_files` holds the stores on files, and `komrade_review_server` writes none. | Reviews are more than marks: text of any length, and the diffs they were made on. |
| `komrade_hq` is the app. | `komrade_hq_state` holds what the app decides, and `komrade_hq` draws. | What the app decides is tested without a window. |
| The app depends on `komrade_review_client` alone. | `komrade_hq_state` depends on `komrade_review_api`. | A sans-IO crate cannot depend on a crate that does IO. `komrade_hq` still reaches the daemon through the client alone. |
| `komrade_sessions_api`, `_server`, `_client`. | Also `komrade_sessions`, for the fleet view. | Merging the reports of several machines is logic. |
| Today's `komrade-api-*` move onto the control plane as `komrade_sessions_*`. | The sessions feature stands next to `komrade-api-*`, which stay. | The session picker and its sources are not changed. |
| `komrade-github` serves the feed. | It does, by repository name, and it keeps its lookup per worktree and its cache for the overview. | The session picker and its sources are not changed. |
| The control plane is served by the daemon. | On its Unix socket alone. | Review acts on a forge as me, and the TCP listener lets anyone on the machine in. |
| — | `xtask`, with three checks. | A rule that nothing checks does not hold. |
