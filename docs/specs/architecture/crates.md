# Crate layout

komrade HQ adds a set of small crates to the workspace.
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
- **Features react through events.**
  A feature's sans-IO crate holds its events as one closed enum, and returns them from its state machine.
  The composition root routes them: no feature holds a bus, and none names another feature.
  See [events](events.md).
- **A contract belongs to who needs it.**
  Review declares the feed, the content, its clones and its stores as traits of its own.
  An adapter crate implements one of them, and review never names an adapter.
- **A contract holds its errors.**
  Each contract has an error for each thing its caller asks, with a variant for each case the caller decides on.
  The rest of what went wrong is the cause, which `exn` carries: see [errors](../guidelines/errors.md).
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
How errors are written is in [the guidelines](../guidelines/errors.md), and what identifies each thing is in [identity](identity.md).

## Checks

`cargo xtask` checks the rules of this document that a machine can decide and the compiler cannot see.
`cargo xtask sans-io` runs one check alone, and `just checks` runs them all.
CI runs each check as a job of its own, so a pull request names the check that failed.

| Check | Fails when |
|---|---|
| `sans-io` | [Sans-IO code](#sans-io-code) is async, or it names a runtime, a socket, the file system, a process, a thread, the system clock, the environment or global randomness, or a feature that does IO is on by default. |
| `dependencies` | A crate depends on a workspace crate that its row in this document does not list, or its row lists one that it does not depend on. A listed crate that does not exist yet is a plan, and passes. |
| `workspace-rules` | A crate builds with another edition than 2024, names a dependency without `workspace = true`, or depends on `async-trait`, or a directory under `crates/` holds a crate that is no member of the workspace. |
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

A sans-IO crate may hold code that does IO behind a cargo feature, and declares that feature:

```toml
[package.metadata.komrade]
io_features = ["ui"]
```

The crate is sans-IO with the feature off, and the check reads it so.
What only such a feature builds is not read: a dependency that is optional and that no other feature turns on, and code under `#[cfg(feature = "ui")]`, with the files of a module that is declared under it.
Such a feature is never on by default, so whoever depends on the crate gets it sans-IO, and its tests build without the feature.
[A feature of the app](#the-app-is-features-and-a-root) holds its view that way.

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
  L["Logic<br/>komrade_review · komrade_review_inbox · komrade_review_diff · komrade_workspace · komrade_sessions (later)"]
  A["Feature APIs<br/>komrade_review_api · komrade_sessions_api"]
  S["App state<br/>komrade_hq_shell · komrade_hq_inbox · komrade_hq_change"]
  IO["IO edge<br/>komrade_control_server · komrade_control_client<br/>komrade_review_server · komrade_review_client<br/>komrade_sessions_server · komrade_sessions_client<br/>komrade_review_git · komrade_review_github · komrade_review_forgejo (later)<br/>komrade_workspace_sqlite · komrade_review_memory · komrade_events<br/>komrade_hq_theme · komrade-github · komrade-git"]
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
The view of a feature of the app is in the crate of that feature, behind its feature `ui`: with it, the crate is part of the IO edge.

## New crates

### Control

| Crate | Holds | Depends on |
|---|---|---|
| `komrade_control_api` | The [control plane](control-plane.md) as types that every feature shares: the `Feature` trait, which names a feature and its operations, state and change as types, the `Operation` trait, which ties an operation to its feature, its answer and its error, the `RequestError` of a request that is unreadable or not served, the messages of a live stream (snapshot, change, resync), the `Subject` trait, which ties a kind of subject of a feature to what names one, and to the state and the change of its stream, the revision and the ID of a run. It knows no feature. | — |
| `komrade_control_server` | The HTTP and WebSocket plumbing in front of any feature: it reads an operation and writes its answer or its error with the right status, sends the snapshot and the changes of a live state to each client, keeps a backlog for each and sends a resync when one overflows, pings its clients, counts the [followers](control-plane.md#followers) of each feature and tells the feature, and answers `501` for a feature that is not mounted. It does the same for each [subject](control-plane.md#subject-streams) that a feature serves a stream of. It declares what a feature gives it to be [mounted](control-plane.md#mounting-a-feature), `FeatureServer`, and the `Publisher` on which a feature publishes its changes, and the same for a kind of subject: `SubjectServer`, and the `SubjectPublisher` on which a feature publishes the changes of each subject by its name. It hands the daemon its routes as an `axum` router to merge into the router of the Unix socket. What it decides about a backlog and a revision is sans-IO code. This crate does IO. | `komrade_control_api` |
| `komrade_control_client` | A client for any feature: `send` takes an operation and returns its answer or its error, each typed by it, and a failure of the transport is a `SendError`, so a caller never takes one for a refusal. It opens and follows a live stream, of a feature or of one of its subjects, which ends with a `StreamError` or a `SubjectStreamError` and does not reconnect. It speaks HTTP and WebSocket over a Unix socket. This crate does IO. | `komrade_control_api` |

### Events

| Crate | Holds | Depends on |
|---|---|---|
| `komrade_events` | The seam of the [event bus](events.md#the-bus): the contract through which an event is put on a bus and taken from it, and the bus in memory. It knows no event: each feature's events are an enum in that feature's own crate, and the bus carries whatever the composition root makes of them. A bus on Redis or on Kafka is another implementation of the same contract, in a crate of its own. Its bus in memory awaits, so it is not sans-IO. This crate does IO. | — |

### Review

| Crate | Holds | Depends on |
|---|---|---|
| `komrade_review` | [Review](../domains/changes.md) as a [state machine](#review-is-a-state-machine): the [changes](../domains/changes.md#change) it knows, because a source stated a checkout on their branch or a forge delivered their pull request, each with its [heads](../domains/changes.md#heads), its base and what its forge says of its pull request, the stacks, how current each forge is, which changes someone has open, the marks and what is unread of each head, the content it holds and which heads to fetch, and later my [reviews](../domains/reviewing.md#reviews): drafts, threads with their anchors and verdicts. It holds the vocabulary of the district as value objects that only hold valid values, in words that name no forge, the configuration of review, [the contracts](#the-contracts-of-review) through which forges, its clones and its stores reach it, each with its errors, the stores it needs as one trait, `ReviewStores`, and its [events](events.md#the-events-of-review), `ReviewEvent`. It reads no worktree, and it has no type for a row, a group, a session or a worktree: those are the inbox's. | `komrade-kernel`, `komrade_review_diff` |
| `komrade_review_inbox` | [The inbox](../domains/changes.md#inbox), which maps the changes of review and the checkouts of a source to items: a generic view of groups, rows with optional attachments, and the sources with the status of each. It holds what each source of rows stated, reads the branches out of a stated set for review, hears each `ReviewEvent`, and reads what review knows of the change that the event names through a view of review that only reads. It attaches to each row the pull request of its branch and its place in its stack, hangs the stacks, gives a change that no checkout has an item, and writes on each row how I stand with it, for the head that a follower asked for, and on each item when it last moved. It holds the contract of a source of rows, `RowSource`, and the names of the inbox: `RowId` and `GroupId`. What names a source, `SourceId`, is review's: review hears which source stated a set of branches. It is a crate of its own so that the compiler keeps a row out of review: it depends on review, and review cannot depend on it. | `komrade_review`, `komrade-kernel` |
| `komrade_review_diff` | The [diff](../domains/reviewing.md#diff) as plain functions over text: a patch as files, hunks and lines, [what is new](../domains/reviewing.md#new-since-my-last-look) between the diff of a seen mark and the diff as it is now, the hash of a file's patch that a viewed mark keeps, the hash of a whole diff, [where a thread sits](../domains/reviewing.md#where-a-thread-sits) in a new diff given its anchor, and the layout of a hunk as one column or as two. It is a crate of its own because review and the app both use it, and because it reads text that someone else wrote. It does not know whether git or a forge wrote a patch. | — |
| `komrade_review_api` | What review says over the control plane, as types of its own: [every operation](control-plane.md#the-operations-of-review) with its answer and its error, the inbox as [live state](control-plane.md#the-live-state-of-review) with its changes, the inbox as a [subject](control-plane.md#the-live-state-of-the-inbox), named by the head that counts as unread, in which each row says its read state, and the change as a [subject](control-plane.md#the-live-state-of-a-change) whose live state is its content, in which a file travels as its patch and the ranges of its new lines. Its tests fix the JSON of every operation and every message. | `komrade_control_api`, `komrade-kernel` |
| `komrade_review_server` | The edge of review inside a daemon: the one task that owns the state machine and the inbox, hands review one input at a time, and carries out what it returns. It follows each source of rows and each forge's feed, hands the branches of a stated set to review and then its rows to the inbox, asks a forge for content and review's clones for commits, loads and stores through the stores of the context it is handed, and hands each of review's events to the inbox first and then to whoever it is told to: the daemon puts them on the bus. It is handed the forges of its machine, which may be none, and finds the one of a repository by its host. It binds the operations of `komrade_review_api` to inputs and maps the types of review and of the inbox to the wire's, publishes every change of the inbox, for each head that someone follows it with, and of each followed change under the next revision, and gives the control server what it needs to mount review. It tells review the time. It reads and writes no file itself, and names no bus. This crate does IO. | `komrade_review`, `komrade_review_inbox`, `komrade_review_api`, `komrade_control_server`, `komrade_control_api` |
| `komrade_review_client` | A typed facade over `komrade_control_client` for review: one method for each operation, the live stream of the inbox, and the stream of one change. It re-exports the types of `komrade_review_api` that its methods name. This crate does IO. | `komrade_review_api`, `komrade_control_client`, `komrade_control_api` |
| `komrade_review_git` | [Review's own clones](../domains/changes.md#reviews-own-clone), through `komrade-git`: one bare clone for each repository, at the directory it is handed. It fetches the head of a pull request and its base branch from the address and the ref it is given, keeps each fetched head under a ref, and reads the commits and the diff between a base and a head as patches. A [local head](../domains/changes.md#heads) is fetched the same way, from the git directory of my clone that its source names, with no network, and it counts the commits between two commits, once [step 17](../plan.md#17-read-and-unread) is built. It fills the contract `Clones`, over the `GitBackend` it is handed: it speaks to git through that contract and its `GitClone` alone. It reads no working tree, searches for no clone of mine and writes into none, and it knows no pull request and never asks a forge's API. It gets in to each forge as its configuration says, by host, and as the user when nothing is said. It works on the blocking pool, and one fetch at a time into one clone. Where a clone is and what its refs are called is sans-IO code. This crate does IO. | `komrade_review`, `komrade-git`, `komrade-kernel` |
| `komrade_review_memory` | The [contracts of review](#the-contracts-of-review) and of the inbox in memory, for tests and for the steps that run over fake data: a source of rows that states what it is told, a forge that delivers the pull requests and the content it is handed, or stays silent, clones that hold the commits and patches of a list, and the stores of review in memory. An implementation of an async contract has an async body, so this code cannot sit in `komrade_review`: it is a crate of its own, and it is not sans-IO, although it touches nothing outside its process. This crate does IO. | `komrade_review`, `komrade_review_inbox`, `komrade-kernel` |
| `komrade_review_github` | GitHub as a [forge](../domains/changes.md#forges) of review. It fills the contracts of a forge for `github.com`: the [feed](../domains/changes.md#githubs-feed), the forge's part of the [content](../domains/reviewing.md#content) of a pull request, and later merging. GitHub cannot tell komrade anything without a webhook, so its feed asks, with one GraphQL query, when review says that someone looks: when it starts to work, when a pull request is opened on a review screen, and when it is asked to. It has no timer. It asks in rounds, one at a time: the two lists of what concerns me, each pull request whole, page after page up to `review.pull_request_limit`, and it holds nothing between two rounds. It reaches GitHub through `komrade-github` alone: it runs no `gh` and opens no connection. It turns what GitHub says into review's words, and what GitHub refuses into the errors of the contracts. It takes no review: no contract hands it one. Which requests an event leads to, and what an answer changes in the set it holds, is sans-IO code. This crate does IO. | `komrade_review`, `komrade-github`, `komrade-kernel` |
| `komrade_review_forgejo` | Later. Forgejo as a forge of review: the same contracts for each Forgejo host of `[review.forges]`, over Forgejo's API, with the token the configuration names. Its [feed](../domains/changes.md#forgejos-feed) is told: it asks once when it starts to work, and applies the webhooks that the daemon hands it after that. It hands the daemon the route that takes them. This crate does IO. | `komrade_review`, `komrade-kernel` |

`komrade_review` depends on `komrade_review_diff` from [the step that brings it the files of a change](../plan.md#14-the-files-of-a-change-from-git).
Until then its row does not list it: the [`dependencies` check](#checks) holds a row to what its crate builds with.

Review has two kinds of source, forges and git, and each adapter has one way to what it reads.
A source of rows, such as the daemon's `CheckoutReporter`, fills the inbox's `RowSource`, and review hears the branches of what it states:

| Adapter | Reads | Through | Fills | How it hears |
|---|---|---|---|---|
| `komrade_review_github` | GitHub, `github.com` | `komrade-github`, which is where GitHub lives in komrade. | `PullRequestFeed`, `PullRequestContent`, later `PullRequestMerge` | It asks, when someone looks. No timer. |
| `komrade_review_forgejo`, later | A Forgejo, by its host | Forgejo's API, over HTTP, from the adapter itself. | `PullRequestFeed`, `PullRequestContent` | It is told, by webhooks. |
| `komrade_review_git` | Review's own clones, and the git of each forge | `komrade-git` | `Clones` | It is asked: fetch this head, read this diff. |
| `komrade_review_memory` | Nothing: it holds what a test hands it. | — | All of them | — |

### Workspace

| Crate | Holds | Depends on |
|---|---|---|
| `komrade_workspace` | [The workspace context](#the-workspace-context): one trait that defines the stores of every feature, by requiring the stores trait of each. Review's is the first, and the factory's joins it later. It holds no store, no logic and no implementation: it is the one place that says what a komrade keeps. | `komrade_review` |
| `komrade_workspace_sqlite` | The stores of a workspace in one SQLite database, `workspace.db`, at the path it is handed: the marks of each change, the kept diffs, what each forge last said of a repository and of a pull request, and later the review log of each change. It implements the store contracts of each feature, one aggregate root at a time, and the tables of one feature know nothing of another's. Its `SqliteWorkspace` is the workspace context over that database: it has every store, and a feature takes it as its own stores. It does not build on `komrade-store-sqlite`: that crate is the factory's SQLite, for issues and counters, and stands on `komrade-issue`, `komrade-workflow`, `komrade-counter` and the kibernetika crates, which review must not pull in. This crate does IO. | `komrade_workspace`, `komrade_review`, `komrade-kernel` |

### HQ

| Crate | Holds | Depends on |
|---|---|---|
| `komrade_hq_shell` | What every feature of the app shares, and the state that belongs to none of them: which screen is in front, where the keys are, and how each live stream stands. It holds the words of a keymap, a binding and a hint, that each feature writes its own keys in, and what the window says of a stream. Later the panels, focus mode, the command palette, the [undo history](../domains/hq.md#undo-and-redo) and the settings. It also holds what names the things that more than one feature speaks of: a row, a change, a pull request, a file of a change. It is told which change the window looks at, and asks for the stream of that change, as it asks for the stream of the inbox. It knows no feature. | `komrade-kernel` |
| `komrade_hq_inbox` | The inbox as [a feature of the app](../domains/hq.md#the-app-as-features), whole: the rows of the inbox as a list with its groups and its trees, in [the order of their last activity](../domains/hq.md#the-inbox-list), the selection, the search, `Unread` and `All`, the filters of [Display options](../domains/hq.md#display-options) with what they leave out, its commands and its keys, the events it states, and an inbox to show without a daemon, as values of the wire types. It is handed the time, and judges the age of an item then. Its view, the list and the strip of the selected row, is drawn with gpui behind the feature `ui`, on macOS alone for now. Without that feature it is sans-IO. | `komrade_hq_shell`, `komrade_hq_theme`, `komrade_review_api`, `komrade_control_api`, `komrade-kernel` |
| `komrade_hq_change` | What a row changes as a feature of the app, whole: what the stream of each change says, held by what names the change, the files of the shown row as a tree, the file I am at, the diff of that file laid out in one column or two, why there are no files to show when there are none, its commands and its keys, the events it states, and what the changes of the fixtures hold, as values of the wire types. Its view, the file tree and the code with the colours of its syntax, is drawn with gpui behind the feature `ui`, on macOS alone for now. Without that feature it is sans-IO. | `komrade_hq_shell`, `komrade_hq_theme`, `komrade_review_api`, `komrade_review_diff`, `komrade_control_api` |
| `komrade_hq_theme` | The look that every view of the app shares: every colour of the mockup as a named token, its fonts, its icons and its small elements. On macOS alone for now. This crate does IO. | — |
| `komrade_hq` | The binary `komrade_hq`, on macOS alone for now, and the composition root of the app: it holds the shell and every feature side by side as one state, routes what a feature says happened to the inputs of the others, and opens the window that draws their views on `gpui` and `gpui-component`, with its title bar and its hints. It runs the tasks that send operations and follow the live stream, and hands what arrives to the state. It asks the sessions to open the session that I choose. It reads and writes the settings and the recently opened, at the paths of `komrade-dirs`. It decides nothing that a feature can decide. This crate does IO. | `komrade_hq_shell`, `komrade_hq_inbox`, `komrade_hq_change`, `komrade_hq_theme`, `komrade_review_client`, `komrade_sessions_client`, `komrade_control_client`, `komrade-dirs`, `komrade-logging`, `komrade-kernel` |

### Sessions

| Crate | Holds | Depends on |
|---|---|---|
| `komrade_sessions` | Later. The [fleet view](../domains/fleet.md#fleet-view) as a state machine: it takes what each machine says and whether the machine answers, and holds the merged view under a revision. It states the fleet's [events](events.md), among them which session works on which branch. | `komrade-kernel` |
| `komrade_sessions_api` | What the fleet says over the control plane: the operation that opens a session, and later the other operations on sessions and machines. Its live state is the fleet view, which holds nothing until [step 24](../plan.md#24-the-sessions-feature) builds it. | `komrade_control_api`, `komrade-kernel` |
| `komrade_sessions_server` | The edge of the sessions inside a daemon: it mounts the feature, and carries out each operation through the sessions it is handed, `SessionsContext`, which the daemon fills over `komrade-machine`. Later it holds the fleet view, from its own machine through `komrade-machine` and the other machines through the mesh, and then depends on `komrade_sessions`, `komrade-machine` and `komrade-net` too. This crate does IO. | `komrade_sessions_api`, `komrade_control_server`, `komrade_control_api`, `komrade-kernel` |
| `komrade_sessions_client` | A typed facade over `komrade_control_client` for the fleet: one method for each operation. This crate does IO. | `komrade_sessions_api`, `komrade_control_client` |

These four stand next to `komrade-api-spec`, `komrade-api-server` and `komrade-api-client`, and replace none of them.
Their tables are a sketch: the fleet's own design decides what is in them.
The three that exist hold the one operation that the app needs today, opening a session: no fleet view and no event.
When the fleet becomes [declared state](fleet.md#the-declared-fleet-a-sketch), the resources and the reconcile loop of each daemon come here too, on the two kibernetika crates.

## Existing crates

The crates that exist today fall into three groups: the ones this design stands on, the two it drops, and the ones that wait for the factories.

### Sessions in tmux, and what they stand on

These crates are the design's ground: sessions in tmux, the fleet, and the daemon.
Each does IO, none is rewritten, and none is held to the [checks](#checks) except `komrade-kernel`.
The last column says what komrade HQ changes in them; "nothing" means that no step of the plan touches the crate.

| Crate | Holds | What changes |
|---|---|---|
| `komrade` | The binary: the CLI, and `komrade daemon`, which builds the real parts and runs `komrade-daemon`. | `komrade daemon` also builds review's clones, the adapter of each forge of the machine, the workspace context over SQLite, the event bus in memory and review's configuration, and hands them to the daemon. It loses `--console`. |
| `komrade-dev` | The development daemon: the same daemon over seeded sessions. | It builds review over `komrade_review_memory`, with seeded pull requests. |
| `komrade-menubar` | The macOS menu bar item: whether the daemon is active, and what it polls. | Nothing. |
| `komrade-daemon` | The host: everything a daemon embeds, assembled from injected parts, the overview and its refresher, the services, health. | It serves the control plane on its Unix socket, mounts review, and is the [composition root of the events](events.md#who-wires-them): it holds the bus it is handed, and the one function that says which input each event becomes. Until the sessions feature exists it is the inbox's source of rows for its machine: its `CheckoutReporter` fills `RowSource` with the worktrees and sessions that the overview knows, read when the overview says that its data changed, and searches nothing. From [step 17](../plan.md#17-read-and-unread) it states the head commit of each branch with its date, read in the git directory of the clone, and from [step 30](../plan.md#30-the-order-of-the-list) the moments of its sessions, which it reads from tmux itself. Later it serves the route that takes a Forgejo's webhooks. It stops serving the console. |
| `komrade-machine` | The application layer of one machine: starting, opening, listing and removing sessions, worktrees, branch naming, configuration, and the workspace that finds worktrees in the projects. | Nothing. |
| `komrade-session` | The session domain: `Session`, matching, the `SessionStore` port and the registry on disk. | Nothing. |
| `komrade-pty` | The process of a session as a contract: `PtyBackend`, `Pty`, `PtyName`. | Nothing. |
| `komrade-tmux` | tmux: the commands, `TmuxPtyBackend`, windows. | It loses the two error variants of layouts, with [`komrade-tmux-layout`](#dropped). |
| `komrade-git` | Git behind a contract: `GitBackend`, with gitoxide. It is the only crate that reads a repository. | It gains what review's clones need, in the shape of `PtyBackend` and `Pty`: `GitBackend` is the factory (`open_clone`), and `GitClone` is the handle to one bare clone: fetching refs of a remote into it, keeping a commit under a ref, the merge base of two commits, the commits between two commits, and the diff between two commits as a patch. `GitoxideBackend` opens a `GitoxideClone`, which does them with gitoxide and starts no `git` command for a clone: a diff is written as the patch that `git diff` writes. `MockGitBackend` opens a clone in memory. A backend can be in no repository (`GitoxideBackend::without_repository`), for the daemon, whose clones are no part of a repository of mine. A fetch gets in as its `Access` says: as the user, with my own git configuration as it is, or with what komrade holds for itself. What it has stays as it is. |
| `komrade-check-git` | The git checks that report the state of a session. | Nothing. |
| `komrade-session-picker` | `komrade session pick`. | Nothing. |
| `komrade-github` | GitHub: the one crate where GitHub lives in komrade. The pull requests of a worktree's clone, the cache the overview reads, merging. How it reaches GitHub is its own matter: through the `gh` CLI for what the picker reads, and for review through one HTTP client with the token that `gh` hands out. No other crate runs `gh` or opens a connection to GitHub. | It gains what GitHub's adapter asks of it, over GitHub's GraphQL API: the open pull requests its login opened and the ones that ask for its review, each whole with how its checks stand, then one pull request, the forge's part of the content of a pull request, and later merging one. It says what an answer asks about waiting. It is never handed a review. What it has stays as it is. |
| `komrade-net` | The mesh, and the only crate that knows iroh. | Nothing. |
| `komrade-protocol` | What machines say to each other, as bytes. | Nothing. The fleet's own work adds the report of a machine. |
| `komrade-api-spec`, `komrade-api-server`, `komrade-api-client` | Today's API between the daemon and the CLI, the picker and the menu bar item. | Nothing. The control plane is served next to it. |
| `komrade-kernel` | The shared kernel: `SessionId`. | It gains the `Repository` and the `MachineName`. |
| `kibernetika-apimachinery` | Kubernetes-like resources: the `Resource` trait, and the `ObjectMeta` every resource carries, with its deletion time and its finalizers. | Nothing. It is for the fleet: the resources of [the declared fleet](fleet.md#the-declared-fleet-a-sketch) build on it, later. |
| `kibernetika-controller-runtime` | Kubernetes-like controllers: the `Controller` trait, `run`, a level-triggered reconcile loop, and `Nudge`. | Nothing. It is for the fleet: the controllers of each daemon run on it, later. |
| `komrade-dirs` | komrade's directories. | It names the directory of review's clones, the database of the workspace, and the files of the app. |
| `komrade-logging` | The setup of logging. | Nothing. |

`komrade-daemon` depends on `komrade_control_api`, `komrade_control_server`, `komrade_review`, `komrade_review_inbox`, for the rows it states, `komrade_review_server` and `komrade_events`.
`komrade` adds `komrade_review_github`, `komrade_review_server` for the context it writes, `komrade_control_server` for its configuration and `komrade_events` for the bus it builds.
With their steps it adds `komrade_review_git` and `komrade_workspace_sqlite`, whose `SqliteWorkspace` is the workspace context it builds, and later `komrade_review_forgejo`.
`komrade-dev` adds `komrade_review_memory`, `komrade_review_inbox` for the rows it seeds, `komrade_review_server` for the context it writes, `komrade_control_server` for its configuration and `komrade_events` for the bus it builds, and `komrade_workspace` for the workspace context it writes over memory.

- **The picker's path is not touched.**
  `komrade-session-picker`, the overview in `komrade-daemon`, the workspace in `komrade-machine`, the cache in `komrade-github` and the menu bar item's switch for polling GitHub stay exactly as they are.
- **Two things ask GitHub for pull requests, and that is accepted.**
  The overview asks from inside a worktree, for the picker.
  GitHub's adapter asks for the pull requests that concern me, for the app, and only while the app is open.
  Both go through `komrade-github`.

### Dropped

| Crate | Why | What goes with it |
|---|---|---|
| `komrade-console` | The desktop app is the UI. | `--console`, the `embed-console` feature, `KOMRADE_ASSETS`, the bundle in `komrade-daemon`, the `dioxus` dependency, and the console recipes of the `justfile`. Nothing depends on the crate. |
| `komrade-tmux-layout` | Nothing applies a layout: starting a session does not read one. | The two error variants in `komrade-tmux` that name it, the `layout` and `layout_file` keys of `[tmux]`, which are read and then ignored, the dependency of `komrade` on it, and `examples/layout-*`. How sessions start does not change. |

The [plan](../plan.md#5-remove-the-dropped-crates) removes them.

### Future: the agent software factory

`komrade-factory`, `komrade-orchestrator`, `komrade-agent`, `komrade-issue`, `komrade-workflow`, `komrade-store-sqlite` and `komrade-counter` stay in the repository for the [agent software factory](../README.md#future-the-agent-software-factory).
Nothing in this design builds on them, and no new crate depends on one.
The [town plan](../townplan/README.md#the-factories-build-on-the-others-and-none-builds-on-them) has factories as a district, marked later, with their contracts to the others: a factory starts sessions through the fleet, hears review's verdict events for its own changes, and keeps its stores in the workspace of its daemon.
There can be several.
Their own design and their crates are not in these specs.
One direction is set for when the factory comes back: its issues and counters become stores of the [workspace context](#the-workspace-context), and `komrade-store-sqlite`, the factory's own SQLite today, is folded into `komrade_workspace_sqlite`.
There is then one crate, and one database for each daemon.
No step of the plan does this, because the factory is out of scope.
`komrade-daemon`, `komrade` and `komrade-dev` depend on them today, and that stays as it is.

## Review is a state machine

`komrade_review` holds review as one value with one entry point.

```rust
impl Review {
    pub fn handle(&mut self, input: Input, now: Timestamp) -> Outputs;
}
```

The sketch shows the shape of the interface, not its final names.
`Timestamp` is a moment on the wall clock, in UTC, that the caller hands in: not a monotonic instant.

| Input | Comes from |
|---|---|
| `BranchesStated` | A source of checkouts, through the inbox's crate, which reads them out of the rows that the source states: the source, the moment, and each branch with its base, its head commit, the date of that commit and where git finds it. Review hears no row. |
| `Delivered`, `FeedFailed` | The feed of a forge: every pull request that concerns me there, or why the forge could not be asked. |
| `FollowersChanged` | The control server: how many follow the inbox, with any choice of head. |
| `ChangeFollowersChanged` | The control server: how many follow one change. |
| `Fetched`, `FetchFailed` | Review's clones: the commits and the patches of one head, or why they are not there. |
| `MarksLoaded`, `KnownPullRequestsLoaded`, `DiffLoaded`, later `ReviewLogLoaded` | The stores: every root once at the start, and a diff or a review log when it is asked for. |
| `ContentArrived`, `ContentFailed` | The forge's part of the content of one pull request. |
| `SessionsChanged`, later | The fleet's event, which the daemon routes: it reaches review as `BranchesStated`, and the inbox as rows. |
| An operation | A client, through the control plane. |

| Output | The edge does |
|---|---|
| `FeedsWork`, `FeedsRest` | Tells every feed that someone follows the inbox, or that nobody does. |
| `LookAt` | Hands each feed the pull requests of its forge that someone has open. |
| `AskNow` | Asks the feed of one forge, by its host, at once. |
| `ReadContent` | Asks the forge of a pull request for its part of the content. |
| `Fetch` | Asks review's clones for the commits and the diff of one head, fetching it when it is not there: from its forge, or from the git directory of my clone for a local head. |
| `PublishChange` | Sends what one change is now to the followers of that change, under its next revision. |
| `Answer` | Answers the operation it belongs to. |
| `Emit` | Hands on a `ReviewEvent`: something happened to a change. The server hands it to the inbox first, and then on, for another feature to react to. |
| `SaveMarks`, `SaveDiff`, `SaveKnownPullRequests`, `SaveKnownContent`, later `SaveReviewLog` | Saves one aggregate root, whole, through its store. |
| `LoadDiff`, later `LoadReviewLog` | Loads one root that review does not hold in memory. |
| `Merge`, later | Asks the forge of a pull request to merge it. |

- **A call never waits.**
  `handle` returns at once, with everything that follows from the input.
- **An operation is answered by an output.**
  Nothing an operation asks for waits for a forge or for a fetch: what arrives later comes on a stream.
- **Review sets no timer.**
  Neither does an adapter: GitHub's asks when review says that someone looks, and Forgejo's is told.
  Review reads the time for what it remembers: when a repository was last current, and when a mark may go.
- **Review names a forge by its host, and the edge finds it.**
  `AskNow` carries the host, and an output about one pull request carries its repository, whose host says which forge it is.
  Review knows which hosts have one, so it never asks where nobody can answer.
- **Review publishes no inbox.**
  It says what happened to a change as an event, and the inbox, which hears it, says what the inbox is now.
- **A review produces no output for a forge.**
  Finishing one returns a `SaveReviewLog`, a `PublishChange` and an `Emit`, and nothing else.
  No output and no contract carries a review to a forge, so nothing can send one there by mistake.
- **A forge that says nothing changes nothing.**
  With no `Delivered` ever arriving, review holds what it loaded from disk, and every operation but `merge` works.
- **The same inputs give the same outputs.**
  A test hands in stated branches, deliveries and followers, and compares the changes and the events that come out.

The inbox is a second value, in `komrade_review_inbox`, that the same task owns.

```rust
impl InboxProjection {
    pub fn stated(&mut self, source: &SourceId, stated: RowsStated);
    pub fn heard(&mut self, event: &ReviewEvent);
    pub fn settle(&mut self, changes: Changes<'_>) -> Option<&Inbox>;
}
```

- **The inbox takes two things**: what a source of rows stated, and an event of review.
  `heard` is one exhaustive `match`, so a new event does not compile until the inbox says whether it shows anything of it.
- **It is worked out again only after a statement or an event.**
  `settle` is handed a view of review that only reads, `Changes`, and returns the inbox when it is another one.
  So whatever an item shows of a change has an event of review behind it.
- **From [step 17](../plan.md#17-read-and-unread) it says what the inbox is for the head that a follower counts**, and the server publishes what changed in it.
  It works out nothing for a head that nobody follows the inbox with.
- **It holds no change, no mark and no pull request.**
  It reads them from review each time, so the two never differ.
- **It reads the branches out of a stated set**, each with its base, its head and where git finds it, so the server can hand them to review before it hands the inbox the rows.

`komrade_review_diff` is plain functions and holds no state.
Each feature of the app has the same shape as review: [the app is features and a root](#the-app-is-features-and-a-root).

## The contracts of review

`komrade_review` declares what it needs from outside as traits, and holds the errors of each.
The first of the table is the inbox's: `komrade_review_inbox` declares it, and review hears of it only as `BranchesStated`.

| Contract | Review asks | Filled by |
|---|---|---|
| `RowSource`, of the inbox | The rows of one source, as a stream: the whole set and the moment it is as of, each time the source has something to say. A row with a branch says its head commit, the date of that commit and where git finds it, and a row says the moments its source knows of it. | `komrade-daemon`, for the worktrees and sessions of its machine. `komrade_review_memory`, from what it is told. |
| `PullRequestFeed` | Rest, or work. These pull requests are open on a review screen. Ask now. The next delivery or failure. | The adapter of each forge: `komrade_review_github`, later `komrade_review_forgejo`. |
| `PullRequestContent` | The forge's part of the content of a pull request: its description, its checks and its timeline. | The adapter of each forge. |
| `Clones` | Fetch this head, from this address and this ref, with the branch it merges into, and say which commit it is compared with. The commits and the diff between this base and this head. How many commits this head holds that this commit does not. | `komrade_review_git`. `komrade_review_memory`, from the heads it is told to hold. |
| `PullRequestMerge`, later | Merge this pull request. | The adapter of a forge that can. An adapter may leave it out. |
| `ChangeMarksStore` | Load the marks of every change. Save the marks of this change. Remove them. | `komrade_workspace_sqlite`. `komrade_review_memory`, for as long as it lives. |
| `DiffStore` | Load the diff of this state. Save this diff. Remove it. | `komrade_workspace_sqlite`. |
| `KnownPullRequestsStore` | Load what every forge last said. Save what this one said. Remove it. | `komrade_workspace_sqlite`. `komrade_review_memory`, for as long as it lives. |
| `KnownContentStore` | Load what a forge last said of this pull request. Save it. Remove it. | `komrade_workspace_sqlite`. |
| `ReviewStore`, later | Load the review log of this change. Save it. Remove it. | `komrade_workspace_sqlite`. |

`LocalChanges`, which step 7 built to read the git state of each worktree, is not in this table: [step 10](../plan.md#10-pull-requests-from-github) removed it.

- **A store works on an aggregate root, and on nothing inside one.**
  The last five are stores, and each loads, saves and removes whole roots of one [aggregate](../domains/reviewing.md#aggregates): the marks of a change, a kept diff, the known pull requests of a forge, the known content of a pull request, the review log of a change.
  A store is named after its root, `ChangeMarksStore` as `KnownPullRequestsStore`, and its methods are `load`, `save` and `remove`.
  No store has a method for a single mark, a single comment or a single pull request.
  Review changes a root in its own state, where the invariants are checked, and hands the store the root as it is then.
- **A contract is a signature without logic.**
  Its methods are async, and `komrade_review` runs none of them: `komrade_review_server` does.
- **An implementation returns only the errors of its contract.**
  The feed fails with a `FeedError`, whatever stood in its way: `NotSignedIn`, `AskedToWait` with a time, or `Unreachable` with a reason.
- **The feed is a stream.**
  Review follows its `next`, and never asks it for a value.
  One adapter is told by its forge and one has to ask, and nothing in review says which.
- **A forge that does not answer leaves what it said.**
  The set of forges may be empty, and then the inbox is too.
- **No contract takes a review.**
  The contracts of a forge bring what the forge knows, and `PullRequestMerge` asks for one thing.
  A review has one way out of review's state: into its own store.
- **A forge is one value that fills the contracts of a forge.**
  One adapter fills them for one kind of forge.
  Whether its feed asks or is told is inside it.
- **The forges of a machine are a closed set.**
  The binary writes it: one variant for each forge crate of its build, GitHub's always and one for each host of `[review.forges]`.
  `komrade_review_server` is handed the set and finds a forge by its host.
  While GitHub's is the only forge crate, the set is its one type.
  No type parameter and no trait object names a forge anywhere else.
- **Every contract has an implementation in memory**, in `komrade_review_memory`.
  Tests, `komrade-dev` and the first steps of the plan run review over it.
- **The contracts are one context.**
  `komrade_review_server` takes them as one trait with an associated type for each, and its facade is concrete.
  A binary writes that context and picks each part.

Adding a forge is a crate and one variant, in the binary.
Nothing in `komrade_review`, the API or the app names a forge.

### One place of a diff

A diff reaches review from git, in [a clone that review keeps](../domains/changes.md#reviews-own-clone), and from nowhere else.

| Step | Contract | Adapter | Does |
|---|---|---|---|
| Which commits | `PullRequestFeed` | The adapter of the forge | Names the head commit of a pull request, its base, and where git fetches it. |
| The commits | `Clones` | `komrade_review_git` | Fetches that head and the base branch into the clone of the repository, once. |
| The commits of a local head | `RowSource`, `Clones` | The source of the checkout, `komrade_review_git` | The source names the head commit, the git directory and the ref of the branch, and it is fetched from there, with no network. |
| The diff | `Clones` | `komrade_review_git` | Reads the commits and the patches between the merge base and the head. |

`komrade_review` holds the files with their patches as content, `komrade_review_diff` parses them and works out what is new, `komrade_review_api` carries them, and the app lays them out.
No forge hands over a diff, and no worktree is read for one.

### The workspace context

What komrade must not lose is kept in stores, and one context defines them all.
It follows the workspace context of gaslightmq.

| Part | Where | Says |
|---|---|---|
| A store contract | The sans-IO crate of the feature that needs it: `ChangeMarksStore`, `DiffStore`, `KnownPullRequestsStore`, `KnownContentStore` and `ReviewStore` in `komrade_review`. | What the feature asks of one store, and the errors of that. Each works on one [aggregate root](../domains/changes.md#aggregates): it loads, saves and removes whole roots. |
| The stores of one feature | The same crate: `ReviewStores`, one trait with an associated type for each store of review. | Everything review keeps. Review reaches its stores through it, and names no store. |
| The workspace context | `komrade_workspace`: `WorkspaceContext`, one trait that requires the stores trait of every feature. | Everything a komrade keeps. A context that lacks a store does not compile. |
| An implementation | `komrade_workspace_sqlite` for a database, `komrade_review_memory` for memory. | How a store keeps what it is handed. |
| The choice | The binary. | Which implementation is behind each store: `komrade daemon` opens `SqliteWorkspace`, the context over one database, and `komrade-dev` writes its own, `DevWorkspace`, over the stores in memory. A test takes the stores in memory as review's stores. |

- **A feature sees its own stores, and no other feature's.**
  `komrade_review_server` is handed the context as review's `ReviewStores`, and does not depend on `komrade_workspace`.
  The factory will get the same context as its own stores trait, for its issues.
- **The context requires, and holds nothing.**
  gaslightmq's context has one set of stores, which it hands out.
  komrade's has the stores trait of each feature as a supertrait, because each feature takes the context as its own stores: `WorkspaceContext: ReviewStores`, with no method of its own.
  Whoever owns a type that has every store says that it is a context, in one line.
  `komrade_review_memory` cannot: it does not know the context, and has review's stores alone.
- **A contract is a signature.**
  The traits are async, because a store waits for a disk or for a service somewhere else.
  A declaration runs nothing, so the crates that hold one stay sans-IO.
- **An implementation returns only the errors of its contract**, and no error names SQLite.
- **A store checks nothing.**
  The invariants of an aggregate are kept by its root, in the sans-IO crate.
  A store is handed a root that is right, and hands back what it was given.
  A root is made again from what was kept through the constructor of the root, so what a database holds cannot break an invariant.
- **There is one workspace context for all stores.**
  When factories come, their stores of issues and of counters become stores of `WorkspaceContext`.
  `komrade-store-sqlite` is then folded into `komrade_workspace_sqlite`: one crate, and one SQLite database for each daemon.
  Until then the two stand side by side, and neither depends on the other.
- **A daemon has one workspace.**
  It holds what that daemon makes: my reviews and marks where I review, and the issues of the factories a daemon hosts.
  Nothing copies a workspace to another daemon.
  Whether reviews should live next to the factory of their change instead is [open](../open-questions.md#where-reviews-live-with-several-factories), and the answer changes which daemon keeps them, and no contract.

## The IO edge

The crates that do IO are async, and run on Tokio.

| Crate | The IO it does |
|---|---|
| `komrade_control_server` | HTTP and WebSocket, on the listener it is handed. |
| `komrade_control_client` | HTTP and WebSocket, over a Unix socket. |
| `komrade_review_server` | One task, its channels and the system clock. |
| `komrade_workspace_sqlite` | One database file. |
| `komrade_events` | None outside its process: the bus in memory awaits its own channels. |
| `komrade_review_client` | Nothing of its own: it calls `komrade_control_client`. |
| `komrade_review_github` | GitHub through `komrade-github`. No timer. |
| `komrade_review_forgejo`, later | HTTP to a Forgejo, and the webhooks the daemon hands it. No timer. |
| `komrade_review_git` | Review's clones, and the fetches into them, through `komrade-git`. No timer. |
| `komrade_review_memory` | None outside its process: it awaits its own channels. |
| `komrade-github` | GitHub. How it reaches it is its own matter: today the `gh` process. |
| `komrade_hq_theme` | None outside its process: it names gpui. |
| `komrade_hq_inbox` and `komrade_hq_change`, with their feature `ui` | None outside their process: they draw with gpui. |
| `komrade_hq` | The window, the keys, timers, and files of its own. |

- **The edge waits, and a sans-IO crate decides.**
  A task in the edge waits for a channel, a stream or a process.
  Then it calls a state machine with what happened.
  That call never waits, so it runs inside the task.
- **GitHub and git are asked on the blocking pool.**
  `komrade-github` and `komrade-git` are blocking crates and stay so.
  An adapter that calls one does so on Tokio's blocking pool, and never on the task of review.
- **The edge exists once.**
  A sans-IO crate has no blocking or async side, so it needs no second variant.

## The app is features and a root

The app is built as the daemon is: from features that never name each other, and a composition root that routes what they say.

```mermaid
flowchart BT
  SH["komrade_hq_shell<br/>what every feature shares"]
  TH["komrade_hq_theme<br/>the look"]
  IN["komrade_hq_inbox<br/>state · view (ui)"]
  CH["komrade_hq_change<br/>state · view (ui)"]
  HQ["komrade_hq<br/>the composition root, and the window"]
  IN --> SH
  CH --> SH
  IN -.->|ui| TH
  CH -.->|ui| TH
  HQ --> IN
  HQ --> CH
  HQ --> SH
  HQ --> TH
```

- **A feature is one crate, whole.**
  `komrade_hq_inbox` holds the state of the inbox and the view that draws it, and `komrade_hq_change` does so for what a row changes.
  Whoever works on a feature works in one crate.
- **The state of a feature is to the app what `komrade_review` is to the daemon.**
  It takes an input and returns its events, and what the window shows of it is a value that it holds:

  ```rust
  impl InboxState {
      pub fn handle(&mut self, input: InboxInput) -> Vec<InboxEvent>;
      pub fn view(&self) -> &InboxView;
      pub fn hints(&self, focus: Focus) -> Vec<Hint>;
  }
  ```

  A feature that decides by the time takes the time as an argument too, as the shell does.
- **The view of a feature is behind its cargo feature `ui`.**
  Without it the crate is sans-IO, builds on any system and tests in a moment, and [the `sans-io` check](#sans-io-code) holds it to that.
  With it, the crate has a module `ui` that draws the view with gpui: a pane that holds what a view keeps between two frames, such as how far a list is scrolled.
  A view decides nothing: a click runs a command of its feature, through a function that the root hands it.
- **Features never name each other.**
  What one tells the others is an event, a closed enum of its crate: `InboxEvent`, `ChangeEvent`.
  They speak of the same things by names that both know, which the shell holds: a `RowId`, as review states it, a `ChangeRef`, which is a `Repository` and a branch, a `PullRequestRef`, which is a `Repository` and the number of the pull request there, and a `FilePath`.
  A feature turns what it was handed into such a name at its edge, as the inbox does with the rows of the wire, so no event carries a bare text or number.
- **The root routes.**
  `komrade_hq` holds the shell and every feature side by side as one state, `Hq`, in its sans-IO module `hq`.
  One function there takes every event and says which input of which feature it becomes, as the daemon's does:

  ```rust
  pub fn route(event: Event) -> Vec<Routed>;
  ```

  It is an exhaustive `match`, so a new event does not compile until the root says what becomes of it.
  A row that the inbox selects becomes the row that the change shows and the change that the shell looks at, and the search field that takes the keys becomes the focus of the shell.
- **The shell knows no feature.**
  `komrade_hq_shell` holds what belongs to none of them: which screen is in front, where the keys are, and how each stream stands.
  It also holds the words that every feature writes its keys in, so a feature holds its own keymap, and the root asks each in turn what a key runs where the keys are.
- **The look is shared, and it is no feature.**
  `komrade_hq_theme` holds the tokens, the icons and the small elements of the mockup, so no view names another to look the same.

`Hq` is what the window drives.

| Input | Comes from | Goes to |
|---|---|---|
| A command | A key, a click or an entry of the palette. | The feature whose command it is. |
| A message of review | The live stream. | The shell, which notes that the stream is live, and the inbox. |
| A message of a change | The stream of the change that the selected row names. The fixtures, without a daemon. | The change, and the shell when it is the change that the window looks at: it notes that the stream is live. |
| The stream of a change did not open, or it ended | The task that follows it. | The shell, when it is the change that the window looks at. |
| An answer or an error | An operation that the app sent. None yet: `refresh` answers nothing that the state decides on. | |
| The stream did not open, or it ended | The task that follows the stream. | The shell. |
| The window opened, or came to the front | The window. | The shell. |

| Effect | The app does |
|---|---|
| Refresh | Sends `refresh` through `komrade_review_client`. |
| Follow the stream | Opens the stream of the inbox for the head that "Unread counts" names, with a wait between two tries until it opens, and says each try that failed. The shell asks again when an open stream ends, and when that option changes: the app then lets go of the stream it has. |
| Look at a change, or at none | Lets go of the stream of the change it followed, which ends it, and follows the one of this change through `komrade_review_client`, with the same choice of head, trying as for the inbox. A change that review does not know is not tried again. |
| Mark a change read, from [step 17](../plan.md#17-read-and-unread) | Sends `mark-read` with the commit of the head it follows the change with, or of the one head the change has. |
| Store the settings or the recently opened, later | Writes the file. |
| Open a page, later | Opens a pull request on its forge in the browser. |

- **A key becomes a command in the window, and a command becomes a change in a feature.**
  A keymap is data of its feature, so a test asks what `J` does while the keys are in a text field.
- **The inbox names the wire types of review.**
  It depends on `komrade_review_api` for them, and not on `komrade_review_client`, which does IO.
- **The app works without a daemon.**
  `komrade_hq --fixtures` hands the state the inbox that the inbox holds itself and what the change says its changes hold, as if their streams had brought them.
  The two are joined by the `ChangeRef` of each change, the same value that the inbox says of a selected row.

## The Cargo workspace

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
│   ├── komrade_review_inbox/
│   ├── komrade_review_diff/
│   ├── komrade_review_api/
│   ├── komrade_review_server/
│   ├── komrade_review_client/
│   ├── komrade_review_github/
│   ├── komrade_review_git/
│   └── komrade_review_memory/
│   # later: komrade_review_forgejo/
├── komrade_workspace/
│   ├── komrade_workspace/
│   └── komrade_workspace_sqlite/
├── komrade_events/
├── komrade_hq/
│   ├── komrade_hq_shell/
│   ├── komrade_hq_inbox/
│   ├── komrade_hq_change/
│   └── komrade_hq_theme/
├── komrade_sessions/
│   ├── komrade_sessions/             # later
│   ├── komrade_sessions_api/
│   ├── komrade_sessions_server/
│   └── komrade_sessions_client/
└── komrade-*/                        # the crates that exist today
```

A group directory has no `Cargo.toml`, and `crates/*` does not skip it: Cargo takes every directory that the glob matches for a crate, and fails on one without a manifest.
`exclude` does not help, because it leaves out the crates below the group directory too.
So the Cargo workspace lists the crates that exist today by two globs that only their hyphenated names match, `"crates/kibernetika-*"` and `"crates/komrade-*"`, and each group by its own: `"crates/komrade_control/*"`, `"crates/komrade_hq/*"`, `"crates/komrade_review/*"`, `"crates/komrade_workspace/*"`.
A crate that is no group, such as `komrade_events`, is listed by its directory: `"crates/komrade_events"`.
The plan asked for a check that `crates/*` skips a group directory; it does not, so the check is another one.
`workspace-rules` fails when a directory under `crates/`, or a directory of a group below it, holds a `Cargo.toml` and is no member of the workspace, so a forgotten glob is caught instead of leaving its crates out without a word.

`komrade_events` is no group: it is one crate, and its directory is its name.
The features of the app, with what they share, are in the group `komrade_hq`, under `crates/` because they are libraries.
The app itself, the binary `komrade_hq`, is at the top level, as every deliverable is.

## Where this differs from the epic

The epic decided a layout.
The sans-IO rule, the fleet and what Tom decided since change it in these places:

| The epic | This document | Why |
|---|---|---|
| The inbox is the pull requests that concern me, and review knows no session. | The inbox is generic, and a source maps its data into it. Today's source states my sessions and worktrees under their projects, and the pull requests that concern me are attached to them. | Tom decided: "I just want to see for each session the pull requests/stacks/worktrees", and "keep it flexible". |
| Every diff comes from GitHub. | Every diff comes from git: `komrade_review_git` fetches the head of a pull request into a clone that review keeps, and reads it there. | Tom: "GitHub can go down, so I want things to work offline on my own network/fleet." |
| `komrade_review_feed_poll`, later `komrade_review_feed_webhook`: the feed is swapped. | One adapter crate for each forge, `komrade_review_github` now and `komrade_review_forgejo` later. GitHub's asks when someone looks, with no timer, and Forgejo's is told by webhooks. | Tom runs a Forgejo too, and decided against webhooks of GitHub and against polling. |
| The feed polls `gh` through `komrade-github`. | GitHub's adapter reaches GitHub through `komrade-github` alone, and no adapter runs `gh`. | Tom: "github goes via komrade_github crate, not gh". |
| Review actions: approve, request changes, comment, on GitHub. | Reviews are komrade's own. `komrade_review` holds them, the workspace keeps them, and no contract of a forge takes one. Merging is a separate contract, `PullRequestMerge`. | Tom: "I am doing reviews in our own komrade review thing and the agentic software factory will work based on my reviews in komrade, not the ones in GitHub." |
| `komrade_review` holds the cache, the stacks and the feed port. | It also holds the changes with their heads, the marks, the content and the reviews, as one state machine. The inbox is a sans-IO crate of its own, `komrade_review_inbox`, which hears review's events. | What the inbox is, is logic, so it belongs in a sans-IO crate, and one stream then brings rows that are complete. Tom decided on 2026-12-07 that review knows changes and no rows, and the compiler holds that when the inbox is another crate. |
| The app joins sessions with pull requests. | Review does, later: the session of a change reaches it as an event of the fleet that the daemon routes. | The same, and features stay decoupled. |
| Features are wired by ports that the daemon fills. | What a feature tells without being asked is an event, on a bus that the composition root wires: `komrade_events`. | Tom: "event driven architecture: I want things to be decoupled and able to react to each other. The composition root wires up the event bus." |
| No crate for the diff. | `komrade_review_diff`. | Review and the app both need it, and neither should hold the other's logic. |
| — | `komrade_review_memory` holds the contracts of review in memory. | They have async bodies, so they cannot be in the sans-IO `komrade_review`, and no check makes an exception. |
| Nothing is kept. | `komrade_workspace` defines the stores of every feature as one context, and `komrade_workspace_sqlite` keeps them in SQLite: marks, what the forges last said, reviews. | Tom: "Should we have a shared workspace context which defines all the stores, just like gaslightmq? … it can be stored in a sqlite for now." |
| `komrade_desktop` is the app. | It is `komrade_hq`, and each feature of it is a crate that holds what the feature decides and its view: `komrade_hq_inbox`, `komrade_hq_change`. | Tom named it, and: "a crate like the review view should own its feature in full". What a feature decides is tested without a window. |
| The app depends on `komrade_review_client` alone. | `komrade_hq_inbox` depends on `komrade_review_api`. | A sans-IO crate cannot depend on a crate that does IO. `komrade_hq` still reaches the daemon through the client alone. |
| `komrade_sessions_api`, `_server`, `_client`. | Also `komrade_sessions`, for the fleet view. | Merging the reports of several machines is logic. |
| Today's `komrade-api-*` move onto the control plane as `komrade_sessions_*`. | The sessions feature stands next to `komrade-api-*`, which stay. | The session picker and its sources are not changed. |
| `komrade-github` serves the feed. | It does, for the pull requests that concern its login, and it keeps its lookup per worktree and its cache for the overview. | The session picker and its sources are not changed. |
| The control plane is served by the daemon. | On its Unix socket alone. | Review holds my reviews, and the TCP listener lets anyone on the machine in. |
| — | `xtask`, with three checks. | A rule that nothing checks does not hold. |
