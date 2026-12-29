# Crate layout

komrade is cut into small crates, as gaslightmq is: vocabulary, logic, the IO edge and applications.
Each crate holds one district of the [town plan](../townplan/README.md), or one side of a contract between two.
This document describes the target layout: every crate, what it holds, what it depends on, and the rules between them.
The [plan](../plan.md) says in which order they arrive, and [the build order](#build-order) below says it per crate.

Some of these crates exist, and their rows say what they hold today.
The others are planned: a row of a crate that does not exist yet is a plan.

## Names

A crate is named with underscores, never hyphens, and its name starts with `komrade_`, or with `kibernetika_` for the Kubernetes-like crates.
`komrade`, the binary of the CLI, carries the name of the product alone.
The name in `Cargo.toml`, the directory and the path in code are then one string, so one search finds all three.
The crates of one group share a directory, and every directory carries the full name of its crate: `crates/komrade_review/komrade_review_api` holds `komrade_review_api`.
A crate of a group whose name does not start with the group's, as `komrade_machine` of `komrade_sessions`, says so in its `Cargo.toml`, with `group = "komrade_sessions"` under `[package.metadata.komrade]`, and lives in that group's directory. Only `komrade_sessions` and `komrade_fleet` hold such crates, and a crate whose name belongs to another group declares none.

The 29 crates that were there before this rule had hyphenated names.
[Step A1b](../plan.md#a1b-crate-names) renamed those that the target keeps with underscores, and each has a row under [ground and applications](#ground-and-applications).
[Step A5](../plan.md#a5-the-feature-and-the-host) renamed the daemon's, `komrade_daemon`, which has its row under [host and picker](#host-and-picker).
The 12 that [leave](#leaves) keep their hyphenated names and their place until they go.
No new crate gets such a name: the [`crate-names` check](#checks) knows those 12 by a list, and the list can only shrink.

## Principles

- **Logic is sans-IO.**
  A sans-IO crate has no async code, no sockets, no file access, no processes, no threads, no system clock, no environment and no global randomness.
  It takes inputs and the current time as arguments, and returns what should happen.
  Tests drive it with plain function calls.
  See [the sans-IO guideline](../guidelines/sans-io.md).
- **Every domain has a sans-IO core.**
  Workspaces, sessions, the Walkie Talkie, orchestration, Komrades, the journal, the fleet, the machine protocol and review are each a state machine: `handle(input, now) -> Vec<Output>`.
  tmux, git, iroh, SQLite, the forges and the agent CLIs are adapters that carry out what a core returns.
- **IO lives at the edge.**
  Only a few crates touch the network, the file system, a process or a runtime.
  They are async and thin, and they call the sans-IO crates.
  No crate comes in a blocking and an async variant.
  See [the IO edge](#the-io-edge).
- **A feature is the same parts each time.**
  A core that decides, an `_api` crate with what travels, a `_server` crate with the one task that owns the core in a daemon, a `_client` crate that is typed, and a `_conformance` crate with what every store of the feature does.
  A feature that needs the outside world has one adapter crate for each thing it reaches.
- **A crate boundary needs a reason.**
  A crate exists because something else reuses it, because it keeps a heavy dependency away from the rest, because it is one side of a contract that can be swapped, or because its types travel to a client.
  Code that always changes together stays in one crate.
- **Dependencies follow the town plan.**
  A feature never depends on another feature.
  Logic depends on vocabulary, the edge depends on logic, and nothing depends on the edge except the host and the binaries.
- **Features react through events.**
  A feature's sans-IO crate holds its events as one closed enum, and returns them from its state machine.
  The composition root routes them: no feature holds a bus, and none names another feature.
  See [events](events.md).
- **A contract belongs to who needs it.**
  Review declares the feed, the content, its clones and its stores as traits of its own, workspaces declares what it needs of git, and sessions what it needs of a terminal runtime.
  An adapter crate implements one of them, and the core never names an adapter.
- **A contract holds its errors.**
  Each contract has an error for each thing its caller asks, with a variant for each case the caller decides on.
  What a library or the system said is text, in a field `reason`.
  No error of a contract names a forge, an HTTP status or a file: a feed that cannot ask is `NotSignedIn`, and not a `GitHubError`.
  See [errors](../guidelines/errors.md).
- **An error is plain data.**
  A sans-IO core returns errors among its outputs, and a test compares them.
  An error crosses the control plane and the mesh as one typed value with one message.
  So no error wraps another one as its source, none is `#[non_exhaustive]`, and nothing names `dyn Error`.
- **Wire types are the API's own.**
  An `api` crate holds its own types and shares none with the logic behind it.
  The `server` crate of a feature maps between the two, so a change inside a core never changes what travels by accident.
- **The app shares types, not logic.**
  HQ, the picker and the CLI reach komrade only through the control plane.
  They name the wire types of a feature, and run none of the feature's logic.
- **Composition is concrete.**
  A contract with several parts is a trait with associated types, and a facade binds them without type parameters of its own.
  Only a binary names a concrete adapter and builds it.
- **Nothing tunable is hardcoded.**
  A timeout, an interval, a size or a count that someone may want to change is a property of a configuration, with a name and a default.

The workspace rules apply to every crate: Rust edition 2024, native async traits and workspace dependency versions.
What identifies each thing is in [identity](identity.md).

## Checks

`cargo xtask` checks the rules of this document that a machine can decide and the compiler cannot see.
`cargo xtask sans-io` runs one check alone, and `just checks` runs them all.
CI runs each check as a job of its own, so a pull request names the check that failed.

| Check | Fails when |
|---|---|
| `sans-io` | [Sans-IO code](#sans-io-code) is async, or it names a runtime, a socket, the file system, a process, a thread, the system clock, the environment or global randomness, or a feature that does IO is on by default. |
| `dependencies` | A crate depends on a workspace crate that its row in this document does not list, or its row lists one that it does not depend on. A listed crate that does not exist yet is a plan, and passes. |
| `workspace-rules` | A crate builds with another edition than 2024, names a dependency without `workspace = true`, or depends on `async-trait`, or a directory under `crates/` holds a crate that is no member of the workspace. |
| `crate-names` | A crate's name does not start with `komrade_` or `kibernetika_` and is not `komrade`, is not in snake case, or is not the name of its directory. A crate lives in the directory of the group its name starts with, or of the group it declares; it may declare only `komrade_sessions` or `komrade_fleet`, the groups of this document that hold crates of other names, and only when its name belongs to no other group. The only crates it lets pass are the 13 hyphenated ones that leave, which it holds as a fixed list. A name on the list that is no crate any more fails too, so the list only shrinks. |
| `wrapped-errors` | An error type holds another error in a field that is not named `error`, its `source()` returns something other than `None`, or it makes another error its source. It also holds the lists of the crates that the error checks let off: see below. |
| `dyn-errors` | Code, a test, a benchmark, an example or an example in a doc comment names `dyn Error`. |
| `exhaustive-errors` | An error type, or a variant of one, is `#[non_exhaustive]`. |
| `error-fields` | An error type has a field without a name, or its field `error` holds something else than an error of a crate of the workspace. |
| `error-messages` | The message of an error leaves out its `error` or its `reason`, or writes it more than once. |
| `error-conversions` | A `From` makes an error type from an error of a library or of the system. |
| `test-support` | A crate that ships builds with a [test-support crate](#test-support-crates), or a crate whose name ends in `_conformance` does not declare itself. |
| `ci-parity` | The CI workflow leaves a check without a job. |

A check reads the names in the code, and not what the code does.
`crate-names` and `test-support` bind every crate of the workspace.
`sans-io` reads every crate: a crate with a row as its row says, and a hyphenated crate as doing IO.
A crate that does IO is read for the modules it declares sans-IO.
`dependencies` covers every crate with a row: the hyphenated crates were written before these rules, and the plan removes them.

The error checks hold every crate but those written before [the error rules](../guidelines/errors.md) that still break them.
`cargo xtask` holds those as two lists that only shrink: the crates that use `exn`, and the older crates that break the rules without it.
A crate that depends on `exn` and is not on the first list fails, and so does a name on either list that is no crate, a crate on the first list that no longer builds with `exn`, and a crate on the second that breaks none of the rules.

No check has an exception for one crate.
Code that needs an async body is not sans-IO, and lives in a crate whose row says so.

The checks live in `xtask/`, which is tooling and not product code.
`cargo xtask --list` prints every check, and CI makes one job of each.

### The macOS job

The window of `komrade_hq` and the views of its features build on macOS alone, so CI lints and tests them in a job of their own, `hq`, on a macOS machine.
GitHub often has no free one, so the job runs only when a change touches something that komrade HQ uses.
`just hq-needed <base>` decides that, on `cargo xtask hq-needed`, in the job on Linux that builds the checks.
It compares a pull request with its base branch, and a push to `main` with the commit before the push.

- What the app uses comes from cargo: the workspace crates that the crates of `just hq-checks` build with, for any system and with any feature, and those that their own tests need.
- A change to `Cargo.lock` counts when a package that the app uses is another one than before.
- A change to the root `Cargo.toml` counts, unless it differs in nothing but its members and its entries for dependencies that no crate of the app names.
- `docs/`, and Markdown outside every crate, do not count.
- Any other file outside the crates counts: the toolchain, a workflow, the justfile.
- The files of `xtask/` that hold this rule count, and the rest of `xtask/` does not.
- When there is no telling, the job runs.

The job `CI`, which branch protection requires, passes when `hq` was skipped for this reason, and fails when `hq` failed or was cancelled.
On `main` it can therefore pass although `hq` did not pass on an earlier push.
So the release workflow runs `just hq-checks` on the tagged commit itself, always, and publishes nothing unless it passes.
A crate of the app that reads a file of `docs/`, or of a crate it does not depend on, would go unseen, so none may.

### Checks to come

| Check | Fails when |
|---|---|
| `mesh-boundary` | A crate other than `komrade_mesh` names iroh. It comes with `komrade_mesh`, in [step F1](../plan.md#f1-one-trust-list). |

A new check joins the list that `cargo xtask --list` prints, from which CI already makes one job for each check.

### Sans-IO code

How sans-IO code is written, and the edge around it, is in [the sans-IO guideline](../guidelines/sans-io.md).
This section says what the check reads.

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
Three kinds of code live behind such a feature:

| Feature | Holds | In |
|---|---|---|
| `ui` | The view of a state, drawn with gpui or with ratatui. | Each [feature of the app](#the-app-is-features-and-a-root), and `komrade_picker`. |
| `memory` | The stores and contracts of a core in memory, whose async methods have a body. For tests and for `komrade-dev`. | The core of each feature that declares a store. |

A trait of a sans-IO crate may declare an async method, because a declaration runs nothing.
A core declares its contracts that way.
Nothing else in sans-IO code names a future, and no sans-IO code has an async block.

A value that says a time, such as `updated_at`, is data and may be anywhere.
Asking the system what time it is happens at the edge alone.

### Test-support crates

A test-support crate is for the tests of other crates, and never ships: only a dev-dependency names it.
A `_conformance` crate holds what every implementation of a store contract does, as one check.
The store in memory and the store in SQLite of a feature both pass it, so a test over memory says something about a daemon.

A crate declares itself test support in its `Cargo.toml`:

```toml
[package.metadata.komrade]
test_support = true
```

Its row says "This crate is test support".
It awaits the store it checks, so it is not sans-IO, although it touches nothing outside its process.

## Layers

```mermaid
flowchart BT
  V["Vocabulary<br/>komrade_kernel · kibernetika_apimachinery · komrade_control_api"]
  L["Logic<br/>komrade_fleet · komrade_mesh_protocol · komrade_workspaces · komrade_session · komrade_agents<br/>komrade_walkie_talkie · komrade_walkie_talkie_listening · komrade_orchestration · komrade_komrades · komrade_journal<br/>komrade_review · komrade_review_inbox · komrade_review_diff · komrade_archive"]
  A["Feature APIs<br/>komrade_fleet_api · komrade_workspaces_api · komrade_sessions_api · komrade_walkie_talkie_api<br/>komrade_orchestration_api · komrade_komrades_api · komrade_journal_api · komrade_review_api"]
  S["App state<br/>komrade_hq_shell · komrade_hq_inbox · komrade_hq_terminal · komrade_hq_change<br/>komrade_hq_start · komrade_hq_mail · komrade_hq_hotline · komrade_hq_board · komrade_hq_komrades · komrade_hq_journal · komrade_hq_fleet · komrade_picker"]
  IO["IO edge<br/>every _server and _client · komrade_control_server · komrade_control_client · komrade_control_mesh<br/>komrade_mesh · komrade_workspaces_git · komrade_machine · komrade_session_files · komrade_journal_files<br/>komrade_review_git · komrade_review_github · komrade_review_memory · komrade_archive_sqlite<br/>komrade_events · komrade_hq_theme · komrade_git · komrade_github · komrade_pty · komrade_tmux"]
  H["Host<br/>komrade_daemon"]
  B["Applications<br/>komrade · komrade_dev · komrade_hq · komrade_menubar"]

  L --> V
  A --> V
  S --> A
  S --> L
  IO --> L
  IO --> A
  H --> IO
  H --> L
  B --> H
  B --> IO
  B --> S
```

An arrow means "depends on".
Every crate below the IO edge is sans-IO.
Of the logic, the app state names `komrade_review_diff` and `komrade_walkie_talkie_listening` alone.
The view of a feature of the app is in the crate of that feature, behind its feature `ui`: with it, the crate is part of the IO edge.

## Crates

### Control

| Crate | Holds | Depends on |
|---|---|---|
| `komrade_control_api` | The [control plane](control-plane.md) as types that every feature shares: the `Feature` trait, which names a feature and its operations, state and change as types, the `Operation` trait, which ties an operation to its feature, its answer and its error, the `RequestError` of a request that is unreadable, not proven or not served, the messages of a live stream (snapshot, change, resync), the `Subject` trait, which ties a kind of subject of a feature to what names one, and to the state and the change of its stream, the `ByteSubject` trait, which ties one whose stream carries [bytes](control-plane.md#byte-streams) to what names one, how a follower looks at it and why it ended, the revision and the ID of a run, and [who asks](control-plane.md#who-asks): the `Actor`, me or a session, and the `Token` that proves it, whose text no `Debug` says. It knows no feature. | `komrade_kernel` |
| `komrade_control_server` | The HTTP and WebSocket plumbing in front of any feature: it reads an operation and writes its answer or its error with the right status, sends the snapshot and the changes of a live state to each client, keeps a backlog for each and sends a resync when one overflows, pings its clients, counts the [followers](control-plane.md#followers) of each feature and tells the feature, and answers `501` for a feature that is not mounted. It does the same for each [subject](control-plane.md#subject-streams) that a feature serves a stream of. It declares what a feature gives it to be [mounted](control-plane.md#mounting-a-feature), `FeatureServer`, and the `Publisher` on which a feature publishes its changes, and the same for a kind of subject: `SubjectServer`, and the `SubjectPublisher` on which a feature publishes the changes of each subject by its name. For a kind of subject with [bytes](control-plane.md#byte-streams) that is `ByteSubjectServer`, which attaches each follower by itself, and the server moves the bytes both ways and drops none. It checks [who asks](control-plane.md#who-asks) before a request reaches a feature, through the contract `Proofs`, which the daemon fills, and hands the actor to the feature with each operation. It hands the daemon its routes as an `axum` router to merge into the router of the Unix socket. What it decides about a backlog, a revision and whether a client still answers is sans-IO code. This crate does IO. | `komrade_control_api` |
| `komrade_control_client` | A client for any feature: `send` takes an operation and returns its answer or its error, each typed by it, and a failure of the transport is a `SendError`, so a caller never takes one for a refusal. It opens and follows a live stream, of a feature or of one of its subjects, which ends with a `StreamError` or a `SubjectStreamError` and does not reconnect. It follows the [bytes](control-plane.md#byte-streams) of a subject as a `ByteReader` and a `ByteWriter`. It asks as me, or as the session whose token its configuration holds. It speaks HTTP and WebSocket over a Unix socket. This crate does IO. | `komrade_control_api` |
| `komrade_control_mesh` | The control plane between two daemons: it serves the features of a daemon to the machines of the fleet over `komrade_mesh`, and reaches the features of another daemon the same way, with the same operations and the same live streams as on the Unix socket. The one who asks is the machine. It is [proposed](../open-questions.md#the-control-plane-over-the-mesh). This crate does IO. | `komrade_control_api`, `komrade_control_server`, `komrade_control_client`, `komrade_mesh`, `komrade_kernel` |

[Step C2](../plan.md#c2-who-asks) adds a Komrade and a machine to who asks.

### Events

| Crate | Holds | Depends on |
|---|---|---|
| `komrade_events` | The seam of the [event bus](events.md#the-bus): the contract through which an event is put on a bus and taken from it, and the bus in memory. It knows no event: each feature's events are an enum in that feature's own crate, and the bus carries whatever the composition root makes of them. A bus on Redis or on Kafka is another implementation of the same contract, in a crate of its own. Its bus in memory awaits, so it is not sans-IO. This crate does IO. | — |

### Fleet

In `crates/komrade_fleet/`.
See [the fleet](../domains/fleet.md) and [the daemon, tmux and the mesh](fleet.md).

| Crate | Holds | Depends on |
|---|---|---|
| `komrade_fleet` | The [fleet directory](../domains/fleet.md#the-fleet-directory) as a state machine, `Fleet::handle(input) -> Vec<Output>`, over its aggregate root, `FleetDirectory`: this daemon's copy, with this machine in it, the [factories](../domains/workspaces.md#factory) declared in it, each with its name, its aliases and its hub, and the [projects](../domains/workspaces.md#project), each with its name, its factory, its aliases, the repositories named for it, with the URL each was named by, its default set, the [codes](../domains/workspaces.md#a-code-for-a-repository) of its repositories, and its directory on this machine (`ProjectDir`), and the rules that keep a name, an alias or a directory to one project, and a code to one repository. It declares, changes and removes a factory or a project in steps that the edge answers: its directory is made (`Output::MakeDirectory`), the fleet directory is saved whole (`Output::Save`), and only a change that was kept is there. It asks for a search of the directory of each project (`Output::Search`), and gives a clone found there to the project whose directory is the deepest around it. It states the fleet's [events](events.md), `FleetEvent`. On a daemon's first start, when its store keeps no directory, `Fleet::founded` makes the directory with this machine, and with no factory and no project. It declares the store of the directory, `DirectoryStore`, that of what the daemon was last told to poll, `PollingStore` for a `PollingChoice`, and the fleet's stores as one trait, `FleetStores`, and two contracts next to the directory: `Pairing`, which pairs this machine with others and says how it stands on the mesh (`MeshState`), and `DaemonHealth`, which says how the daemon is doing (`Health`) and changes what it polls. Behind its feature `memory`, all of them in memory. In the target it also holds the keys, the labels and the capacity of the machines, each entry as a resource with a spec and a status, how two copies settle (the later write of an entry wins), [placement](../domains/fleet.md#placement), the roles that the directory gives a daemon, and which Komrade lives where. | `komrade_kernel` |
| `komrade_fleet_api` | What the fleet says over the control plane: the feature `fleet`, the directory as live state (`Directory`, `DirectoryChange`), with how the machine stands on the mesh (`Mesh`), the health of the daemon as a subject (`Daemon`, `Health`), and its operations: `declare-factory`, `change-factory` and `remove-factory`, `declare-project`, `change-project` and `remove-project`, `pair-machine`, `add-machine`, `list-machines` and `remove-machine`, and `change-polling`. In the target also declaring a Komrade, and the state of each machine. Its tests fix the JSON. | `komrade_control_api`, `komrade_kernel` |
| `komrade_fleet_server` | The one task that owns the fleet in a daemon, over a `FleetContext`: it loads the directory from the store it is handed, or on the first start has the fleet make the directory and saves it, has the directories of the projects made and searched through the context's `ProjectDirs`, publishes its changes, hands out its events (`FleetEvents`) and the directory as it is (`directory`), and is the `FeatureServer` that the control plane mounts. A store that cannot load leaves the directory unavailable. It pairs through the context's `Pairing` aside from that task, and serves the health of the daemon as a subject of its own (`HealthServer`), both also without a directory. In the target it also asks the mesh which machines answer and brings the copies of other machines up to date. This crate does IO. | `komrade_fleet`, `komrade_fleet_api`, `komrade_control_server`, `komrade_control_api`, `komrade_mesh`, `komrade_kernel` |
| `komrade_fleet_client` | A typed facade over `komrade_control_client` for the fleet: one method for each operation, the directory as it is now, and the stream of the health of the daemon. This crate does IO. | `komrade_fleet_api`, `komrade_control_client`, `komrade_control_api` |
| `komrade_fleet_conformance` | What every store of the directory does, as one check, `check`, over a `StoreUnderTest`: the store in memory and `komrade_archive_sqlite` pass it. This crate is test support. This crate does IO. | `komrade_fleet`, `komrade_kernel` |
| `komrade_mesh_protocol` | What two daemons say before they trust each other, and how a stream between them is opened: the pairing request and its answers, the kinds of stream (the control plane, the terminal of a session), their framing, and the ALPN they are spoken under. Bytes in and bytes out, with no connection. It replaces `komrade-protocol`. | `komrade_kernel` |
| `komrade_mesh` | The mesh, and the only crate that knows iroh: the key of a daemon, the trust list, pairing with a ticket, and a stream of bytes to a machine by its name. It moves the bytes of `komrade_mesh_protocol` and does not know what a stream says. It replaces `komrade-net`. This crate does IO. | `komrade_mesh_protocol`, `komrade_kernel` |

In the target `komrade_fleet` builds its resources on `kibernetika_apimachinery`, which is sans-IO by its row, so the `sans-io` check holds `komrade_fleet` to it.
`komrade_workspaces` does so today: a workspace that is being removed stays until its worktrees are gone.
[Step A3](../plan.md#a3-the-fleet-of-one) built the directory of one machine, whose entries have no status yet, so `komrade_fleet` does not depend on it yet.

### Workspaces

In `crates/komrade_workspaces/`.
See [workspaces](../domains/workspaces.md).

| Crate | Holds | Depends on |
|---|---|---|
| `komrade_workspaces` | [Projects and workspaces](../domains/workspaces.md) as resources, each with what is wanted and what is. The side of the hub: it names a workspace, asks for its placement, and holds what each should be, with what its first session is started with, and what its machine says it is. The side of the machine: given what is bound to it and what it found, what to do so that the two agree: a clone, a worktree for each repository, also for one that joins a workspace later, and which worktrees are discovered. Which directories are searched for worktrees and when, each by itself: once it has a project, when a search is due, and for a worktree that is to be adopted and is not known. What was cut off when a daemon ended, and how it is finished. Everything it knows as one `Tree`, which it states each time that is another one. The grammar of an [address](../domains/workspaces.md#address). It declares what it needs of git (`Checkouts`), of its store (`WorkspaceStore`) and of whoever runs something in a workspace (`Occupants`, which has it join a workspace that was adopted, ends it before the worktrees go, and says what is in a directory and ends what is named there) and of whoever knows the forges (`Merges`, which says whether a branch was merged at the commit that is checked out) and, until `[projects]` leaves, of whoever knows the worktrees in no project (`OutsideProjects`) as contracts, each with its errors, and states its [events](events.md), among them that a workspace was made and asks for a first session, and that one goes. How the tabs of each workspace are [laid out in panes](../domains/workspaces.md#its-tabs-and-panes), as a second root, `PaneLayout`, with a state machine of its own, `Layouts`, and its store, `LayoutStore`: there a session is an ID and nothing else. It names no other part of a session and no terminal runtime. It reads no file and starts nothing. Behind its feature `memory`, those contracts in memory. A number or a link that I type is looked up by the contract `ForgeItems`, which review fills in the daemon, and it finds the open pull requests and issues that have my words in their titles. What it said counts for a minute, in memory alone. | `kibernetika_apimachinery`, `komrade_kernel` |
| `komrade_workspaces_api` | What workspaces say over the control plane: the feature `workspaces`, its [operations](control-plane.md#the-operations-of-workspaces), the tree of every project as live state (`Tree`, `TreeChange`), and the subjects `build-directories`, `worktree-files` and `layouts`, with the rule that says where a session is shown that nobody placed. A second rule is here as a stated exception, because the CLI and HQ both ask me and must agree on it: whether what I agreed to lose covers what a workspace holds now (`ToGiveUp::covers`). `ToGiveUp::consent` only converts one type into the other. In the target also changing its title. Its tests fix the JSON. | `komrade_control_api`, `komrade_kernel` |
| `komrade_workspaces_server` | The one task that owns the workspaces in a daemon, over a `WorkspacesContext`: it is told the projects of the factories that the daemon is the hub of, carries out what the core returns, with the store, the `Checkouts`, the `Occupants`, the `Merges` and the `OutsideProjects` it is handed, each on a task of its own, so a clone holds up nothing, searches a directory when the core says so, tells it every five minutes that a search is due, on `kibernetika_controller_runtime`, asks to finish what was cut off, once for each workspace, publishes what is another one in the tree, hands out the events (`WorkspacesEvents`), looks for the worktrees in no project every ten seconds while somebody follows the tree, measures the build directories of a project, or of what is in none, while somebody follows them, and is the `FeatureServer` that the control plane mounts, and the `SubjectServer` of `build-directories`. Its `WorktreeFilesServer` is the one of `worktree-files`, whose worktrees it reads while somebody follows them. Its `LayoutsServer` is the one of `layouts`: a change of one is published and answered at once, and saved after that. In the target it also hears from the machines that host the workspaces of its projects. This crate does IO. | `komrade_workspaces`, `komrade_workspaces_api`, `komrade_control_server`, `komrade_control_api`, `kibernetika_controller_runtime`, `komrade_kernel` |
| `komrade_workspaces_client` | A typed facade over `komrade_control_client` for workspaces: one method for each operation, the tree as it is now, its live stream, the stream of the build directories of a project, the one of the files of a worktree, and the one of the layouts. This crate does IO. | `komrade_workspaces_api`, `komrade_control_client`, `komrade_control_api` |
| `komrade_workspaces_git` | The clones and worktrees of a machine, through `komrade_git`: it makes the clone of a repository that has none, with the keys of the machine and without asking for anything, makes the worktree of each repository of a workspace, finds the worktrees that are there already and states them as discovered, says what removing one, or a whole clone, would lose, and removes it, measures and cleans the build directories of one, and says which files git tracks in one. It fills `Checkouts`. It replaces what `komrade_machine` does with git, whose own `BuildDirs` goes with the old picker in [step A6](../plan.md#a6-the-clients). This crate does IO. | `komrade_workspaces`, `komrade_git`, `komrade_kernel` |
| `komrade_workspaces_conformance` | What every store of workspaces does, with the store of their layouts next to it, as one check. This crate is test support. This crate does IO. | `komrade_workspaces`, `komrade_kernel` |

No crate of workspaces names a session: the feature [`sessions`](#sessions) owns them, and the host routes what the two tell each other.

### Sessions

In `crates/komrade_sessions/`, with `komrade_agents` next to it in `crates/komrade_agents`.
See [sessions](../domains/sessions.md) and [agents, hooks and status](agents.md).

The three crates of the feature exist, and hold the one operation that HQ needs today: opening a session.
They stand next to `komrade-api-spec` and `komrade-api-server`, and hold no live state and no event yet.
They grow into the feature of the target, and do not leave.

The crates under them are cut as the [sans-IO guideline](../guidelines/sans-io.md) asks, since [step A4b](../plan.md#a4b-sessions-the-core): the decisions are in the sans-IO core `komrade_session`, the terminal runtime in `komrade_machine`, and the records in [the archive](#the-archive-context), which took over the files of `komrade_session_files`.
`komrade_session`, `komrade_session_files`, `komrade_session_conformance` and `komrade_machine` live in the group's directory, `crates/komrade_sessions/`, and each declares the group in its `Cargo.toml`.

| Crate | Holds | Depends on |
|---|---|---|
| `komrade_agents` | Each [agent CLI](agents.md) that komrade knows, as data: the program, what it calls its largest and its fastest model, how I start it by hand, what it is told first about the work that a workspace is for, what makes it load komrade's plugin for one session, the files of that plugin, which hold its hooks and komrade's [skills](agents.md#the-skills), and what each of its hook events means for the [status](../domains/sessions.md#status) of a session, `AgentEvent`, which holds nothing of what was said. Its states are those of the Program Status Protocol. Today it knows Claude Code. In the target also what a hook may answer: hold a stop, hand over text, refuse a call with a reason. For an agent CLI without hooks: what the title of its terminal and the process in front say. It also says how the text of an issue or a pull request goes into the [first message](agents.md#starting-an-agent) of an agent. It writes the [text around mail](../domains/walkie-talkie.md#the-text-around-a-message) that a command prints, in which no line of a sender looks like one of komrade. It starts no process and writes no file. | — |
| `komrade_session` | The sessions of one machine as a state machine, `Sessions::handle(input, now) -> Vec<Output>`, with views that only read. A session, `Session`, is the aggregate root: a terminal in a directory, with an ID and the name of its terminal, `TerminalName`. A session was handed its directory, or a worktree was made for it, and then its branch, its prompt and where it was started from go to its workspace in [step A4](../plan.md#a4-workspaces-the-core). It decides what opening a session means (show its terminal, or start it and show it to nobody, start it again first when it is down, refuse when its directory is gone or out of reach), shows a terminal that komrade did not start, finds or starts my shell in a directory that is no session, matches a loose query to a session (`SessionMatch`), finds the session that an `Owner` started, hands out the names of terminals (after the directory, with a number when one is taken), and ends a session by forgetting it first and ending its terminal last, after sending the clients of the one who asks to the lobby, and keeps it again when its terminal does not end (`Lobby`, `Bulletin`, whose words are chosen from the moment handed in). A request is answered in steps under a `Ticket`: each step is an output that asks a contract for something (keep or remove a record, start, show or end a terminal), and the edge comes back with how it went. The ID of a new session and the time are handed in. Its [events](events.md), `SessionsEvent`, say that a session started or ended. It signs the ID of a session with a `TokenKey` and tells a token that it signed from any other. It declares its contracts, each with its errors: `SessionStore`, the records it keeps, `TokenKeyStore`, the key of the tokens, and `Terminals`, the terminal runtime. Behind its feature `memory`, both in memory. It reads no file, starts no process and names no tmux: whether a directory is there comes in with what the machine sees. It holds the [place](../domains/sessions.md#its-place) of a session, `Place` (a workspace, the home of a Komrade, or none), and the name of the terminal of a session there, its address with the project first: `komrade/fix-inbox/claude`. A session keeps its place and its name in it, and is renamed with its terminal. The place follows from the directory when it is not kept: which directory is which place is handed in, and also says where a terminal lives that komrade did not start: it lists each of those, but never the lobby. It is then kept, and a session that is in a workspace never takes its worktree along. It ends every session of a workspace, each terminal before its record, and none while another session is in a directory that goes next. What the agent of a session does follows from what is reported of it, `AgentStanding::after`, whatever the order in which the reports arrive and whatever becomes of the clock. | `komrade_kernel`, `komrade_agents` |
| `komrade_session_files` | `SessionStore` over files: one TOML file for each session, `<id>.toml`, in `sessions` of the data directory. It reads the files of the registry of before as they are, and writes them in the same form, its sans-IO module `kept`, so no session is lost and an older komrade reads them. A daemon keeps its sessions in the archive now: it reads these files once, to [take them over](../domains/sessions.md#where-the-records-are), and writes none. The place and the name are keys that an older komrade does not know, and drops when it writes the file. This crate does IO. | `komrade_session`, `komrade_kernel` |
| `komrade_session_conformance` | What every `SessionStore` does, as one check, `check`, over a `StoreUnderTest`, and what every `TokenKeyStore` does, `check_token_key`, over a `TokenKeyStoreUnderTest`. The stores of the archive and those in memory pass both, and `komrade_session_files` passes the first. This crate is test support. This crate does IO. | `komrade_session` |
| `komrade_machine` | The terminal runtime of one machine: `PtyTerminals` fills `Terminals` of `komrade_session` over `komrade_pty`, with `komrade_tmux` in production. It lists the terminals that are alive with their windows, starts one with my shell or a command in a directory, shows one (switches the client that I used last or the one that is named, or attaches), reads the screen of one, types a line in one once its shell reads, sends the clients of one to another, announces on the status line of one, renames one, and ends one. Its `Client` is the edge of the sessions for the CLI and the daemon: for each call it reads the records and the terminals, hands them to the core, asks it one request and carries out what the core returns, and decides nothing of the sessions. It attaches to a terminal as a stream of bytes, `AttachedPty`, for whoever draws it themselves. In the target `komrade_sessions_server` is that edge. Its `AgentFiles` are what the hooks of an agent leave in the runtime directory for a daemon that did not hear them, and the lock that says that an agent runs. It names a branch after a prompt as `komrade_workspaces` does. Its git parts (the worktree of a session, and what removing one would lose) and its projects stay here until [step D6](../plan.md#d6-the-old-factory-leaves) replaces or deletes them. This crate does IO. | `komrade_agents`, `komrade_session`, `komrade_workspaces`, `komrade_pty`, `komrade_tmux`, `komrade_git`, `komrade_dirs`, `komrade_kernel` |
| `komrade_sessions_api` | What the feature `sessions` says over the control plane. Today the operations that start, rename, end and prune sessions, a start and an end with the worktree of the session until [step D6](../plan.md#d6-the-old-factory-leaves), those that start, show and read a terminal, the terminal of one session as a subject whose stream is bytes, and as live state the sessions of a machine, each with its place, its name, its branch, its prompt and how its terminal stands, and the terminals that komrade did not start. It checks the names of tmux and the command that an operation takes. It hands out the token of a session, `take-session-token`, and says who asks, `who-am-i`. It takes what is reported of the agent of a session, `report-agent`, and the live state says of each session what its agent does. In the target also the operations that start an agent in one and name the main session of a workspace. Its tests fix the JSON. | `komrade_control_api`, `komrade_kernel` |
| `komrade_sessions_server` | The edge of the sessions inside a daemon: it mounts the feature, and carries out each operation through the sessions it is handed, `SessionsContext`, which the daemon fills over `komrade_machine`. It publishes what of their list is another one: while someone follows, it looks when they start, after each operation but the one that reads a terminal, and every five seconds. What the host tells it of the workspaces comes through a `SessionsHandle`, and one task does it in order: which directory is which place, a worktree that was adopted, a first session, and a workspace whose sessions end. A place that could not be kept is tried again. It fills `Proofs` of `komrade_control_server` through the same context. It serves the terminal of a session as a stream: each follower gets an attach of its own from `SessionsContext`, which is let go of with the stream. In the target it is the one task that owns `komrade_session` on a machine: it tells the core the time, hands it one input at a time, and carries out its outputs through `komrade_machine` and the store it is handed. It hands what a hook reports to the core, which reads it through `komrade_agents`. This crate does IO. | `komrade_sessions_api`, `komrade_control_server`, `komrade_control_api`, `komrade_kernel` |
| `komrade_sessions_client` | A typed facade over `komrade_control_client` for the sessions: one method for each operation, the live state as a stream, and the terminal of a session as one. This crate does IO. | `komrade_sessions_api`, `komrade_control_client`, `komrade_control_api` |

In the target `komrade_sessions_server` also depends on `komrade_session`, `komrade_machine` and `komrade_agents`.

### Walkie Talkie

In `crates/komrade_walkie_talkie/`.
See [the Walkie Talkie](../domains/walkie-talkie.md).

| Crate | Holds | Depends on |
|---|---|---|
| `komrade_walkie_talkie` | Mail between addresses as a state machine: [messages](../domains/walkie-talkie.md#message) with their types, mailboxes, [safehouses](../domains/walkie-talkie.md#safehouse), read state, questions and their answers. Given what a recipient is doing, how a message reaches it and when: now, at a tool boundary, when its turn ends, or later. What is still owed to another machine, and what that machine has confirmed. A request that arrives twice changes nothing. It declares its store, `MailStore`, and asks who can be written to by its contract `Addresses`. It states its [events](events.md). Behind its feature `memory`, that store in memory. [What is built](../domains/walkie-talkie.md#what-is-built) says how much of this there is. | `komrade_kernel` |
| `komrade_walkie_talkie_api` | What the Walkie Talkie says over the control plane: the feature `walkie-talkie`, its operations (send, reply, check, ask and wait, hand over from another machine), the mailbox of an address as live state, and where the newest message of a scope is as a subject. Its tests fix the JSON. | `komrade_control_api`, `komrade_kernel` |
| `komrade_walkie_talkie_server` | The one task that owns the mail of a daemon: of the factories it is the hub of, and of the Komrades that live on it. It keeps mail in the store it is handed before anything else, hands it to other machines until they confirm, and mounts the feature. This crate does IO. | `komrade_walkie_talkie`, `komrade_walkie_talkie_api`, `komrade_control_server`, `komrade_control_api`, `komrade_kernel` |
| `komrade_walkie_talkie_client` | A typed facade over `komrade_control_client` for mail. The CLI and `komrade hook` use it. This crate does IO. | `komrade_walkie_talkie_api`, `komrade_control_client`, `komrade_control_api` |
| `komrade_walkie_talkie_listening` | [Listening](../domains/walkie-talkie.md#listening): going through the messages of a scope as they are sent, and missing none. It says what to show, what to say and what to ask for next, and whoever holds it asks. It is a crate of its own because the CLI and the app both use it, and because the app depends on no client. | `komrade_walkie_talkie_api` |
| `komrade_walkie_talkie_conformance` | What every store of mail does, as one check. This crate is test support. This crate does IO. | `komrade_walkie_talkie`, `komrade_kernel` |

### Orchestration

In `crates/komrade_orchestration/`.
See [orchestration](../domains/orchestration.md).

| Crate | Holds | Depends on |
|---|---|---|
| `komrade_orchestration` | [Missions, tasks, dispatches and gates](../domains/orchestration.md) as a state machine: a task and what it depends on, which tasks are ready, a dispatch as one attempt with its outcome, the count of failed attempts and the breaker, a gate and its resolution, and the board of a factory as a view. It takes as inputs that a session stopped, that a worker reported, and what review decided about a change, and says what that makes of a task. The brief of a worker, as text built from a task. It declares its store, `MissionStore`, and states its [events](events.md). A task is its own, and may carry the issue of a tracker it is linked to: it declares the contract `Tracker`, which an adapter of a tracker fills. It names no session runtime, no review and no tracker. Behind its feature `memory`, that store in memory. | `komrade_kernel` |
| `komrade_orchestration_api` | What orchestration says over the control plane: the feature `orchestration`, the operations of a coordinator and of a worker, and the board of a factory as a subject. Its tests fix the JSON. | `komrade_control_api`, `komrade_kernel` |
| `komrade_orchestration_server` | The one task that owns orchestration in a hub, over the store it is handed. It mounts the feature. This crate does IO. | `komrade_orchestration`, `komrade_orchestration_api`, `komrade_control_server`, `komrade_control_api`, `komrade_kernel` |
| `komrade_orchestration_client` | A typed facade over `komrade_control_client` for orchestration. This crate does IO. | `komrade_orchestration_api`, `komrade_control_client`, `komrade_control_api` |
| `komrade_orchestration_conformance` | What every store of missions does, as one check. This crate is test support. This crate does IO. | `komrade_orchestration` |
| `komrade_orchestration_linear` | Later. Linear as a [tracker](../domains/orchestration.md#where-a-task-comes-from): it fills the contract `Tracker` of orchestration with the issues that concern a factory, and writes the state of a task back to its issue when asked to. It turns what Linear says into the words of orchestration. This crate does IO. | `komrade_orchestration`, `komrade_kernel` |
| `komrade_orchestration_github` | Later. GitHub Issues as a tracker, the same contract, through `komrade_github`. This crate does IO. | `komrade_orchestration`, `komrade_github`, `komrade_kernel` |

### Komrades

In `crates/komrade_komrades/`.
See [Komrades](../domains/komrades.md).

| Crate | Holds | Depends on |
|---|---|---|
| `komrade_komrades` | A [Komrade](../domains/komrades.md) and its triggers as a state machine: mail to its name, a schedule, and filters on events. Given what arrived and the time, whether it wakes, with which brief, and what waits while it works. When its next schedule is due. It declares its store, `KomradeStore`, and states its [events](events.md). It reads no memory of a Komrade and starts no session. Behind its feature `memory`, that store in memory. | `komrade_kernel` |
| `komrade_komrades_api` | What Komrades say over the control plane: the feature `komrades`, its operations (change the triggers, wake, pause, resume) and what each Komrade of a machine is doing as live state. Its tests fix the JSON. | `komrade_control_api`, `komrade_kernel` |
| `komrade_komrades_server` | The one task that owns the Komrades that live on a machine: it keeps the home directory of each, waits for the next schedule, and mounts the feature. This crate does IO. | `komrade_komrades`, `komrade_komrades_api`, `komrade_control_server`, `komrade_control_api`, `komrade_kernel` |
| `komrade_komrades_client` | A typed facade over `komrade_control_client` for Komrades. This crate does IO. | `komrade_komrades_api`, `komrade_control_client`, `komrade_control_api` |
| `komrade_komrades_conformance` | What every store of Komrades does, as one check. This crate is test support. This crate does IO. | `komrade_komrades` |

### Journal

In `crates/komrade_journal/`.
See [the journal](../domains/journal.md).

| Crate | Holds | Depends on |
|---|---|---|
| `komrade_journal` | The [journal](../domains/journal.md) as a state machine: what happened, with who did it and to what, the number that each entry gets, and the tail. In the target also the totals for each kind and hour, the last budget of each forge, what retention drops, and the store that it declares, `JournalStore`, with that store in memory behind its feature `memory`. | `komrade_kernel` |
| `komrade_journal_api` | What the journal says over the control plane: the feature `journal` and its tail as live state. Whatever a client does not know in an entry reads as `Unknown`. The words of an entry are here as a stated exception to "the app shares types, not logic", because the CLI and HQ must say the same of it: `words` writes who did it and what happened as one line. Its tests fix the JSON. | `komrade_control_api`, `komrade_kernel` |
| `komrade_journal_server` | The journal of a daemon: whoever hosts it records what happened, and the feature is mounted from it. This crate does IO. | `komrade_journal`, `komrade_journal_api`, `komrade_control_server`, `komrade_control_api` |
| `komrade_journal_client` | Read the tail and follow it, for HQ and the CLI. This crate does IO. | `komrade_journal_api`, `komrade_control_client` |
| `komrade_journal_files` | `JournalStore` over files: one append-only file of JSON lines for each day and class, in the state directory. This crate does IO. | `komrade_journal` |
| `komrade_journal_conformance` | What every store of the journal does, as one check. This crate is test support. This crate does IO. | `komrade_journal` |

### Review

In `crates/komrade_review/`.
These crates exist, except Forgejo's adapter.
See [changes](../domains/changes.md) and [reviewing](../domains/reviewing.md).

| Crate | Holds | Depends on |
|---|---|---|
| `komrade_review` | [Review](../domains/changes.md) as a [state machine](#review-is-a-state-machine): the [changes](../domains/changes.md#change) it knows, because a source stated a checkout on their branch or a forge delivered their pull request, each with its [heads](../domains/changes.md#heads), its base and what its forge says of its pull request, the stacks, how current each forge is, which changes someone has open, the marks and what is unread of each head, the content it holds and which heads to fetch, and later my [reviews](../domains/reviewing.md#reviews): drafts, threads with their anchors and verdicts. It holds the vocabulary of the district as value objects that only hold valid values, in words that name no forge, the configuration of review, [the contracts](#the-contracts-of-review) through which forges, its clones and its stores reach it, each with its errors, the stores it needs as one trait, `ReviewStores`, and its [events](events.md#the-events-of-review), `ReviewEvent`. It reads no worktree, and it has no type for a row, a group, a session or a worktree: those are the inbox's. It looks a pull request or an issue up by its number for the one who asks, finds the open ones by words of their titles, in what it knows and on the forges when it is asked to, and has a forge say the text of one, and keeps nothing of any of these. | `komrade_kernel`, `komrade_review_diff` |
| `komrade_review_inbox` | [The inbox](../domains/changes.md#inbox), which maps the changes of review and the checkouts of a source to items: a generic view of groups, rows with optional attachments, and the sources with the status of each. It holds what each source of rows stated, reads the branches out of a stated set for review, hears each `ReviewEvent`, and reads what review knows of the change that the event names through a view of review that only reads. It attaches to each row the pull request of its branch, with the [code](../domains/workspaces.md#a-code-for-a-repository) of its repository when it is told one, or the one that merged it, and its place in its stack, hangs the stacks, gives a change that no checkout has an item, and writes on each row how I stand with it, for the head that a follower asked for, and on each item when it last moved. Later it lists the sessions that the feature `sessions` states under the row of their workspace, and writes on each item the [roll-up](../domains/sessions.md#status) of their statuses. It holds the contract of a source of rows, `RowSource`, and the names of the inbox: `RowId` and `GroupId`. What names a source, `SourceId`, is review's: review hears which source stated a set of branches. It is a crate of its own so that the compiler keeps a row out of review: it depends on review, and review cannot depend on it. | `komrade_review`, `komrade_kernel` |
| `komrade_review_diff` | The [diff](../domains/reviewing.md#diff) as plain functions over text: a patch as files, hunks and lines, a patch with every line of its file around it, given the text of that file, [what is new](../domains/reviewing.md#new-since-my-last-look) between the diff of a seen mark and the diff as it is now, the hash of a file's patch that a viewed mark keeps, the hash of a whole diff, [where a thread sits](../domains/reviewing.md#where-a-thread-sits) in a new diff given its anchor, and the layout of a hunk as one column or as two. It is a crate of its own because review and the app both use it, and because it reads text that someone else wrote. It does not know whether git or a forge wrote a patch. | — |
| `komrade_review_api` | What review says over the control plane, as types of its own: [every operation](control-plane.md#the-operations-of-review) with its answer and its error, the inbox as [live state](control-plane.md#the-live-state-of-review) with its changes, the inbox as a [subject](control-plane.md#the-live-state-of-the-inbox), named by the head that counts as unread, in which each row says its read state, and the change as a [subject](control-plane.md#the-live-state-of-a-change) whose live state is its content, in which a file travels as its patch and the ranges of its new lines. Its tests fix the JSON of every operation and every message. | `komrade_control_api`, `komrade_kernel` |
| `komrade_review_server` | The edge of review inside a daemon: the one task that owns the state machine and the inbox, hands review one input at a time, and carries out what it returns. It follows each source of rows and each forge's feed, tells them when someone looks, hands the branches of a stated set to review and then its rows to the inbox, asks a forge for content and review's clones for commits, loads and stores through the stores of the context it is handed, and hands each of review's events to the inbox first and then to whoever it is told to: the daemon puts them on the bus. It is handed the forges of its machine, which may be none, and finds the one of a repository by its host. It binds the operations of `komrade_review_api` to inputs and maps the types of review and of the inbox to the wire's, publishes every change of the inbox, for each head that someone follows it with, and of each followed change under the next revision, and gives the control server what it needs to mount review. It tells review the time. It reads and writes no file itself, and names no bus. This crate does IO. | `komrade_review`, `komrade_review_inbox`, `komrade_review_api`, `komrade_control_server`, `komrade_control_api`, `komrade_kernel` |
| `komrade_review_client` | A typed facade over `komrade_control_client` for review: one method for each operation, the live stream of the inbox, and the stream of one change. It re-exports the types of `komrade_review_api` that its methods name. This crate does IO. | `komrade_review_api`, `komrade_control_client`, `komrade_control_api` |
| `komrade_review_git` | [Review's own clones](../domains/changes.md#reviews-own-clone), through `komrade_git`: one bare clone for each repository, at the directory it is handed. It fetches the head of a pull request and its base branch from the address and the ref it is given, keeps each fetched head under a ref, and reads the commits and the diff between a base and a head as patches. A [local head](../domains/changes.md#heads) is fetched the same way, from the git directory of my clone that its source names, with no network, it counts the commits between two commits, and it reads [one file whole](../domains/changes.md#the-whole-of-one-file) as a fetched head has it. It fills the contract `Clones`, over the `GitBackend` it is handed: it speaks to git through that contract and its `GitClone` alone. It reads no working tree, searches for no clone of mine and writes into none, and it knows no pull request and never asks a forge's API. It gets in to each forge as its configuration says, by host, and as the user when nothing is said. It works on the blocking pool, and one fetch at a time into one clone. Where a clone is and what its refs are called is sans-IO code. This crate does IO. | `komrade_review`, `komrade_git`, `komrade_kernel` |
| `komrade_review_memory` | The [contracts of review](#the-contracts-of-review) and of the inbox in memory, for tests and for the steps that run over fake data: a source of rows that states what it is told, a forge that delivers the pull requests and the content it is handed, or stays silent, clones that hold the commits and patches of a list, and the stores of review in memory. An implementation of an async contract has an async body, so this code cannot sit in `komrade_review`: it is a crate of its own, and it is not sans-IO, although it touches nothing outside its process. This crate does IO. | `komrade_review`, `komrade_review_inbox`, `komrade_kernel` |
| `komrade_review_github` | GitHub as a [forge](../domains/changes.md#forges) of review. It fills the contracts of a forge for `github.com`: the [feed](../domains/changes.md#githubs-feed), the forge's part of the [content](../domains/reviewing.md#content) of a pull request, and later merging. GitHub cannot tell komrade anything without a webhook, so its feed asks, with one GraphQL query and a second one for what was merged, when review says that someone looks: when it starts to work, when a pull request is opened on a review screen, and when it is asked to. It has no timer. It asks in rounds, one at a time: the two lists of what concerns me, each pull request whole, page after page up to `review.pull_request_limit`, and it holds nothing between two rounds. It reaches GitHub through `komrade_github` alone: it runs no `gh` and opens no connection. It turns what GitHub says into review's words, and what GitHub refuses into the errors of the contracts. It takes no review: no contract hands it one. Which requests an event leads to, and what an answer changes in the set it holds, is sans-IO code. This crate does IO. | `komrade_review`, `komrade_github`, `komrade_kernel` |
| `komrade_review_forgejo` | Later. Forgejo as a forge of review: the same contracts for each Forgejo host of `[review.forges]`, over Forgejo's API, with the token the configuration names. Its [feed](../domains/changes.md#forgejos-feed) is told: it asks once when it starts to work, and applies the webhooks that the daemon hands it after that. It hands the daemon the route that takes them. This crate does IO. | `komrade_review`, `komrade_kernel` |
| `komrade_review_conformance` | What every store of review does, as one check: the marks, the kept diffs, what the forges last said, and the review logs. This crate is test support. This crate does IO. | `komrade_review` |

What the target changes in review is small.
A row of the inbox is a [workspace](../domains/workspaces.md), which the feature `workspaces` states, with the sessions under it that the feature `sessions` states, and the host routes both, so `komrade_daemon`'s own reporter goes.
A finished review states its [verdict](events.md), which the host routes to orchestration.

Review has two kinds of source, forges and git, and each adapter has one way to what it reads.
A source of rows, today the daemon's `CheckoutReporter` and the features `workspaces` and `sessions` from [step A5](../plan.md#a5-the-feature-and-the-host), fills the inbox's `RowSource`, and review hears the branches of what it states:

| Adapter | Reads | Through | Fills | How it hears |
|---|---|---|---|---|
| `komrade_review_github` | GitHub, `github.com` | `komrade_github`, which is where GitHub lives in komrade. | `PullRequestFeed`, `PullRequestContent`, later `PullRequestMerge` | It asks, when someone looks. No timer. |
| `komrade_review_forgejo`, later | A Forgejo, by its host | Forgejo's API, over HTTP, from the adapter itself. | `PullRequestFeed`, `PullRequestContent` | It is told, by webhooks. |
| `komrade_review_git` | Review's own clones, and the git of each forge | `komrade_git` | `Clones` | It is asked: fetch this head, read this diff. |
| `komrade_review_memory` | Nothing: it holds what a test hands it. | — | All of them | — |

### Archive

In `crates/komrade_archive/`.
See [the archive context](#the-archive-context).

| Crate | Holds | Depends on |
|---|---|---|
| `komrade_archive` | The [archive context](#the-archive-context): one trait that requires the stores trait of every feature that keeps something in a daemon's database: review, workspaces, the sessions, the Walkie Talkie, orchestration, Komrades and the fleet. It holds no store, no logic and no implementation: it is the one place that says what a komrade keeps. | `komrade_review`, `komrade_workspaces`, `komrade_session`, `komrade_walkie_talkie`, `komrade_orchestration`, `komrade_komrades`, `komrade_fleet` |
| `komrade_archive_sqlite` | The stores of a daemon in one SQLite database, `archive.db`, at the path it is handed. It implements the store contracts of each feature, one aggregate root at a time, and the tables of one feature know nothing of another's. Its `SqliteArchive` is the archive context over that database. It moves the database a daemon kept before the archive had its name, `workspace.db`, to `archive.db` once. It holds the steps from each [version of the archive](../domains/reviewing.md#the-version-of-the-archive) to the next, and copies an archive before it takes one. With the step that gives it the sessions, and the one that gives it what the daemon polls, it takes over what it is handed of them, `FormerFiles`, and does not know where that was kept. It passes the conformance check of each feature in its tests. This crate does IO. | `komrade_agents`, `komrade_archive`, `komrade_review`, `komrade_workspaces`, `komrade_session`, `komrade_walkie_talkie`, `komrade_orchestration`, `komrade_komrades`, `komrade_fleet`, `komrade_kernel` |

The journal is not in the archive: its entries are files, where `jq` and scripts find them.

### HQ

In `crates/komrade_hq/`, with the binary `komrade_hq` at the top level.
See [HQ](../domains/hq.md) and [the app is features and a root](#the-app-is-features-and-a-root).

| Crate | Holds | Depends on |
|---|---|---|
| `komrade_hq_shell` | What every feature of the app shares, and the state that belongs to none of them: which screen is in front, where the keys are, and how each live stream stands. It holds the words of a keymap, a binding and a hint, that each feature writes its own keys in, and what the window says of a stream. It says whether the list of the [factories](../domains/hq.md#the-switch-of-factories) is open, and not which one is chosen. It holds [the tabs](../domains/hq.md#the-tabs-of-a-workspace) of each workspace that I opened, by their names and their places alone, with what the "+" after them offers, the menu of a session, and which session that I started is still to come to the front. It holds the [panes](../domains/hq.md#terminal-panes) that they are in too, and works out where each is drawn in the room that the window has, and where a tab lands that I drag. How they are laid out it hears from the daemon, and it draws what I do there at once, before the daemon answers. Later the panels, focus mode, the [undo history](../domains/hq.md#undo-and-redo) and the settings. It also holds what names the things that more than one feature speaks of: a row, a change, a pull request, a file of a change. It is told which change the window looks at, and asks for the stream of that change, as it asks for the streams of the inbox, of the sessions, of the fleet, of the layouts and of my mailbox. It names what several features are told: which projects a list is about (`Within`), and whether I look at the window (`Attention`). It knows no feature. | `komrade_agents`, `komrade_kernel`, `komrade_control_api`, `komrade_workspaces_api` |
| `komrade_hq_inbox` | The inbox as [a feature of the app](../domains/hq.md#the-app-as-features), whole: the rows of the inbox as [cards](../domains/hq.md#cards) under their [headings](../domains/hq.md#headings), with what the live state of the sessions says of each session and with what of my mail waits for me, in [their order](../domains/hq.md#the-inbox-list), the selection of a card or a heading, what is collapsed, the projects that it is told to list alone, with how many things need me in each, the search, `Workspaces` and `Inbox`, the filters of [Display options](../domains/hq.md#display-options) with what they leave out, its commands and its keys, the question before a workspace ends, the events it states, and an inbox to show without a daemon, as values of the wire types. It is handed the time, and judges the age of an item then. Its view, the list, is drawn with gpui behind the feature `ui`, on macOS alone for now. Without that feature it is sans-IO. | `komrade_hq_shell`, `komrade_hq_theme`, `komrade_review_api`, `komrade_sessions_api`, `komrade_workspaces_api`, `komrade_control_api`, `komrade_kernel` |
| `komrade_hq_change` | What a row changes as a feature of the app, whole: what the stream of each change says, held by what names the change, the files of the shown row as a tree, every one of its worktrees or only those that changed, the file I am at, the diff of that file laid out in one column or two, [the whole of a file](../domains/hq.md#the-whole-of-a-file) in its place, why there are no files to show when there are none, its commands and its keys, the events it states, and what the changes of the fixtures hold, as values of the wire types. Its view, the file tree and the code with the colours of its syntax, is drawn with gpui behind the feature `ui`, on macOS alone for now. Without that feature it is sans-IO. | `komrade_hq_shell`, `komrade_hq_theme`, `komrade_review_api`, `komrade_review_diff`, `komrade_workspaces_api`, `komrade_control_api`, `komrade_kernel` |
| `komrade_hq_theme` | The look that every view of the app shares: every colour of the mockup as a named token, its fonts, its icons and its small elements. On macOS alone for now. This crate does IO. | — |
| `komrade_hq_terminal` | The terminals as a feature of the app, whole: which sessions are in sight and at which one I am, when each is attached to and how its stream stands, the grid of a terminal emulator that is fed its bytes, with the colours to draw, what I select there, and the bytes of what I do with the keys, the mouse and a paste. It says which size the terminal has, and whether that counts for the session, and it names bytes, sizes and ends in types of its own. The emulator is `alacritty_terminal`, which one private module names. It keeps no history, because tmux does. Its view draws the grid with gpui behind the feature `ui`, on macOS alone for now, and turns keys, composed text and the mouse into inputs. Without that feature it is sans-IO. | `komrade_hq_shell`, `komrade_hq_theme`, `komrade_kernel` |
| `komrade_hq_start` | Starting work as a feature of the app, whole: the fields of [the dialog](../domains/hq.md#starting-a-workspace-and-a-session), its lists and their search, who starts first and with what, what the daemon proposes for what I typed, one question at a time, what came of making it, also when only a part of it is there, its keys, the events it states, and answers of a daemon that is not there, for the fixtures. It decides nothing of workspaces: names, branches and what is there already are what the daemon says. A number or a link is asked about once, when I stop typing. Words are asked about twice: at once in what is known, and on the forges when I stop typing. A question that still waits is dropped when I empty the field, close the dialog or make the workspace. Its view is drawn with gpui behind the feature `ui`, on macOS alone for now. Without that feature it is sans-IO. | `komrade_hq_shell`, `komrade_hq_theme`, `komrade_workspaces_api`, `komrade_fleet_api`, `komrade_sessions_api`, `komrade_review_api`, `komrade_agents`, `komrade_kernel` |
| `komrade_hq_mail` | The Walkie Talkie as a feature of the app: my safehouses and those of a workspace, the one that is open and how far I read it, and what waits for me. It is sans-IO. It has no view and takes no answer yet: both come with step B4, the view behind the feature `ui`. | `komrade_hq_shell`, `komrade_kernel`, `komrade_walkie_talkie_api`, `komrade_walkie_talkie_listening`, `komrade_control_api` |
| `komrade_hq_hotline` | [The Hotline and the Briefing](../domains/hq.md#the-hotline-and-the-briefing) as one feature of the app, whole: the questions that wait for me in their order, the one I am at, which of them may be decided on its row and why another may not, the words that I did not send, the answers that did not leave yet, and taking one back or changing it. It is one crate for two screens, because they share one state and features never name each other. It is handed the time, and says when an answer leaves. Its views are behind the feature `ui`. Without that feature it is sans-IO. | `komrade_hq_shell`, `komrade_walkie_talkie_api`, `komrade_sessions_api`, `komrade_control_api`, `komrade_kernel` |
| `komrade_hq_board` | The board of a factory as a feature of the app, whole: its tasks in columns, the filter by mission and by project, the card I am at, and the gates that wait for me. Its view is behind the feature `ui`. Without that feature it is sans-IO. | `komrade_hq_shell`, `komrade_orchestration_api`, `komrade_control_api` |
| `komrade_hq_komrades` | The Komrades as a feature of the app, whole: each with what it is doing, its triggers and its missions. Its view is behind the feature `ui`. Without that feature it is sans-IO. | `komrade_hq_shell`, `komrade_komrades_api`, `komrade_fleet_api`, `komrade_control_api` |
| `komrade_hq_journal` | The journal as a feature of the app, whole: the tail, the filter by kind, actor, machine, subject and words, the totals, and the selection. Its view is behind the feature `ui`. Without that feature it is sans-IO. | `komrade_hq_shell`, `komrade_journal_api`, `komrade_control_api` |
| `komrade_hq_fleet` | The fleet as a feature of the app, whole: the machines with what runs on each, the factories with their hub and their projects, and pairing. Its view is behind the feature `ui`. Without that feature it is sans-IO. | `komrade_hq_shell`, `komrade_fleet_api`, `komrade_control_api` |
| `komrade_hq` | The binary `komrade_hq`, on macOS alone for now, and the composition root of the app: it holds the shell and every feature side by side as one state, routes what a feature says happened to the inputs of the others, and opens the window that draws their views on `gpui` and `gpui-component`. It runs the tasks that send operations and follow the live stream, and hands what arrives to the state. It follows the terminal of each session that it is attached to, and asks the daemon to start one, to end one and to open one in my terminal, through `komrade_sessions_client`. It adopts, starts, archives and removes workspaces through `komrade_workspaces_client`, and reads which factories and projects there are through `komrade_fleet_client`, whose live state it follows. It holds [the switch of factories](../domains/hq.md#the-switch-of-factories) in its sans-IO module `factories`, which joins the fleet and the inbox and tells the inbox which projects to list. It follows my mailbox through `komrade_walkie_talkie_client`, and tells the inbox what of it waits for me. It asks the daemon to change how the tabs of a workspace are laid out, and follows that. It reads and writes the settings, the recently opened and what I left in front in each workspace, at the paths of `komrade_dirs`. It decides nothing that a feature can decide. This crate does IO. | `komrade_hq_shell`, `komrade_hq_inbox`, `komrade_hq_change`, `komrade_hq_terminal`, `komrade_hq_theme`, `komrade_review_client`, `komrade_sessions_client`, `komrade_workspaces_client`, `komrade_fleet_client`, `komrade_control_client`, `komrade_control_api`, `komrade_dirs`, `komrade_logging`, `komrade_kernel`, `komrade_hq_start`, `komrade_hq_mail`, `komrade_hq_hotline`, `komrade_walkie_talkie_client`, `komrade_hq_board`, `komrade_hq_komrades`, `komrade_hq_journal`, `komrade_hq_fleet`, `komrade_orchestration_client`, `komrade_komrades_client` |

The new features of the app depend on `komrade_hq_theme` too, as the inbox and the change do, for what their views share.
Their rows list it once they are built: the theme does IO, and the `sans-io` check does not let the row of a planned sans-IO crate list a crate that does.

### Host and picker

`komrade_daemon` exists, and grows with the plan.

| Crate | Holds | Depends on |
|---|---|---|
| `komrade_daemon` | Everything a daemon embeds, assembled from injected parts: it mounts each feature on the control plane in the roles that the fleet directory gives this machine, serves the control plane on the Unix socket and to the fleet over the mesh, and is the [composition root of the events](events.md#who-wires-them): one exhaustive `match` says which input of which feature each event becomes, and a second one which journal entry. It installs the daemon as a service and reports its health. It never builds its own parts: it names the store of the sessions by its type, `MachineContext`, and the binary opens it. It carries the old factory until [step D6](../plan.md#d6-the-old-factory-leaves). This crate does IO. | `komrade-api-server`, `komrade-api-spec`, `komrade-net`, `komrade-issue`, `komrade-workflow`, `komrade-store-sqlite`, `komrade-factory`, `komrade-orchestrator`, `komrade-agent`, `komrade_agents`, `komrade_machine`, `komrade_git`, `komrade_tmux`, `kibernetika_controller_runtime`, `komrade_control_api`, `komrade_control_server`, `komrade_events`, `komrade_fleet`, `komrade_fleet_api`, `komrade_fleet_server`, `komrade_workspaces`, `komrade_workspaces_api`, `komrade_workspaces_server`, `komrade_journal`, `komrade_journal_api`, `komrade_journal_server`, `komrade_kernel`, `komrade_review`, `komrade_review_inbox`, `komrade_review_server`, `komrade_session`, `komrade_sessions_api`, `komrade_sessions_server`, `komrade_archive_sqlite`, `komrade_control_mesh`, `komrade_walkie_talkie`, `komrade_walkie_talkie_server`, `komrade_orchestration`, `komrade_orchestration_server`, `komrade_komrades`, `komrade_komrades_server` |
| `komrade_picker` | The picker as state, whole: the worktrees of the tree and the sessions, under their project, or their entry of `[projects]`, the tmux sessions that komrade did not start, the pull request of each row as review's inbox states it, what was opened last, the search by words in any order, the marks, the dialog that starts a session, what each key asks for, the steps of a removal, and what it says when no daemon answers. Whoever runs it hands in the messages of the live streams and the answers to its requests. Its view is drawn with ratatui behind the feature `ui`. Without that feature it is sans-IO. | `komrade_review_api`, `komrade_workspaces_api`, `komrade_sessions_api`, `komrade_fleet_api`, `komrade_control_api`, `komrade_kernel` |

## Ground and applications

The crates that were there before the rules and that the target keeps: the ground that the target stands on, and the applications.
[Step A1b](../plan.md#a1b-crate-names) renamed them with underscores, and their binaries kept the names they are installed under.
Each row says what the crate holds today, and what the plan changes in it.

### Ground

None is rewritten: `komrade_session` and `komrade_machine`, which [step A4b](../plan.md#a4b-sessions-the-core) redesigned, have their rows under [sessions](#sessions).

| Crate | Holds | Depends on |
|---|---|---|
| `komrade_kernel` | The names that more than one district uses: `SessionId`, `MachineName`, `Repository`, with the URL of its remote (`RemoteUrl`) and how I named it (`NamedRepository`), its short name (`RepositoryCode`), `BranchName`, `CommitId`, the host of a forge (`ForgeHost`), and, since [step A2](../plan.md#a2-names), `FactoryName`, `ProjectName`, `WorkspaceName`, `SessionName`, `KomradeName` and the [`Address`](addresses.md) built from all of them but the first, with `FolderName`, which may hold a `.`, and `WorkspaceAddress`, the project, the folders and the name of a workspace, from [step A4](../plan.md#a4-workspaces-the-core), and `SessionAddress`, a session in one, each a value object with its own error. A name of a factory, a project, a workspace, a session or a Komrade follows the grammar of addresses, so it holds no `/`, `@`, `.` or `:`. `SessionId` leaves once nothing names it. `ItemReference`, a pull request or an issue as I type it: its number, or a link to it. | — |
| `kibernetika_apimachinery` | Kubernetes-like resources: the `Resource` trait, and the `ObjectMeta` every resource carries, with its deletion time and its finalizers. The resources of the fleet and of workspaces build on it. | — |
| `kibernetika_controller_runtime` | Kubernetes-like controllers: the `Controller` trait, `run`, a level-triggered reconcile loop, and `Nudge`. The reconcile loop of each machine runs on it. This crate does IO. | — |
| `komrade_git` | Git behind a contract: `GitBackend`, with gitoxide, and `GitClone` for the bare clones komrade keeps. It is the only crate that reads a repository, and the one that [watches](../domains/changes.md#what-wakes-the-rows) the git directories of clones for a branch that moves, `HeadWatch`, and for an index that is written, `IndexWatch`. This crate does IO. | — |
| `komrade_github` | GitHub: the one crate where GitHub lives in komrade, asked over its GraphQL API with the token that `gh` hands out. This crate does IO. It also says what has a number in some repositories, and the text of that, and finds the open pull requests and issues of some repositories by words of their titles, in one search. Each answer says what the question cost of the points of the login and how many are left, when GitHub says so, also when the answer is of no use, and whether GitHub was asked at all. | — |
| `komrade_pty` | A terminal runtime as a contract: `PtyBackend`, `Pty`, `PtyName`, with typing a line into a session once its shell reads, and attaching to a session as a stream of bytes, `PtyStream`. This crate does IO. | — |
| `komrade_tmux` | tmux behind that contract: the commands, `TmuxPtyBackend`, windows. A stream is `tmux attach` in a PTY of its own, `TmuxStream`, and tmux itself holds which of its clients are streams. This crate does IO. | `komrade_pty` |
| `komrade_dirs` | komrade's directories, and the database of the archive, `archive.db`, with its copies in `backups` and where it was before, `workspace.db`, and the files whose content the archive took over. It names what the hooks of the agents left, in the runtime directory, and the plugin of each agent CLI. It comes to name the journal, the homes of Komrades and the root of workspaces. This crate does IO. | — |
| `komrade_logging` | The setup of logging. This crate does IO. | — |

### Applications

`komrade_hq` has its row [above](#hq).

| Crate | Holds | Depends on |
|---|---|---|
| `komrade` | The binary `komrade`: the CLI, and `komrade daemon`, which builds the real parts and runs the daemon. Its `komrade factory`, `komrade project` and `komrade machine` are each a call of the client of the fleet, its `komrade workspace` one of the client of the workspaces, but for `komrade workspace start`, which is one for each of proposing it, starting it and starting its first session, its session commands go through the client of the sessions, it runs the picker of `komrade_picker` over those clients and review's, and `komrade daemon` mounts both over the archive, the workspaces with `komrade_workspaces_git`. In the target its commands are [the CLI](../cli.md), each a call of a feature's client and `komrade daemon` builds every adapter and hands them to `komrade_daemon`. `komrade agent` becomes an agent in the session I am in and leaves a process next to it that says when it exits, and `komrade hook` is what its hooks run: all three report to the daemon. This crate does IO. | `komrade_agents`, `komrade_daemon`, `komrade-net`, `komrade_picker`, `komrade-store-sqlite`, `komrade_control_api`, `komrade_control_server`, `komrade_control_client`, `komrade_events`, `komrade_fleet`, `komrade_fleet_server`, `komrade_fleet_client`, `komrade_workspaces`, `komrade_workspaces_server`, `komrade_workspaces_client`, `komrade_workspaces_git`, `komrade_sessions_client`, `komrade_walkie_talkie_client`, `komrade_walkie_talkie_listening`, `komrade_walkie_talkie_server`, `komrade_journal`, `komrade_journal_client`, `komrade_review`, `komrade_review_client`, `komrade_review_server`, `komrade_review_git`, `komrade_review_github`, `komrade_archive_sqlite`, `komrade_machine`, `komrade_session`, `komrade_session_files`, `komrade_git`, `komrade_github`, `komrade_pty`, `komrade_tmux`, `komrade_dirs`, `komrade_kernel`, `komrade_logging` |
| `komrade_dev` | The binary `komrade-dev`, the development daemon: the same daemon over seeded parts in memory. It seeds projects, workspaces, sessions in them with a token each, worktrees that nobody adopted, and mail between those sessions and me. In the target it seeds a board too. This crate does IO. | `komrade_daemon`, `komrade-api-server`, `komrade-api-spec`, `komrade-store-sqlite`, `komrade_control_api`, `komrade_control_server`, `komrade_events`, `komrade_review`, `komrade_review_inbox`, `komrade_review_memory`, `komrade_review_server`, `komrade_session`, `komrade_sessions_api`, `komrade_sessions_server`, `komrade_archive`, `komrade_fleet`, `komrade_fleet_server`, `komrade_workspaces`, `komrade_workspaces_server`, `komrade_walkie_talkie`, `komrade_walkie_talkie_server`, `komrade_journal`, `komrade_dirs`, `komrade_kernel`, `komrade_logging` |
| `komrade_menubar` | The binary `komrade-menubar`, the macOS menu bar item. It follows the health of the daemon through the control plane, and its menu changes what the daemon polls. In the target it also shows what needs me. This crate does IO. | `komrade_control_api`, `komrade_control_client`, `komrade_fleet_client`, `komrade_dirs` |

## Leaves

The hyphenated crates that the target does not keep.
They keep their names until the plan removes them, in the step named.

| Crate | Goes to | Step |
|---|---|---|
| `komrade-api-spec`, `komrade-api-server` | The control plane. Since [A6](../plan.md#a6-the-clients) nothing is there but the health, and the issues and the workflow of the old factory, and `komrade-api-client` is gone. `GET /api/health` stays, in `komrade_daemon`. | [D6](../plan.md#d6-the-old-factory-leaves) |
| `komrade-net`, `komrade-protocol` | `komrade_mesh`, `komrade_mesh_protocol`. | [F1](../plan.md#f1-one-trust-list) |
| `komrade-factory`, `komrade-orchestrator`, `komrade-issue`, `komrade-workflow`, `komrade-counter`, `komrade-agent`, `komrade-store-sqlite` | `komrade_orchestration` and `komrade_komrades`: issues and workflows are redone as tasks and dispatches, and agent definitions are gone. | [D6](../plan.md#d6-the-old-factory-leaves) |

## Build order

The crates arrive in the order of [the plan](../plan.md).

| Phase | Crates | Result |
|---|---|---|
| A · The model | `komrade_fleet`, `komrade_fleet_api`, `komrade_fleet_server`, `komrade_fleet_client`, `komrade_fleet_conformance`, `komrade_workspaces`, `komrade_workspaces_api`, `komrade_workspaces_server`, `komrade_workspaces_client`, `komrade_workspaces_git`, `komrade_workspaces_conformance`, `komrade_archive`, `komrade_archive_sqlite`, `komrade_daemon`, `komrade_picker`, `komrade_hq_start`, `komrade_hq_terminal`, `komrade_session`, `komrade_session_files`, `komrade_session_conformance`, `komrade_machine`, and `komrade_sessions_api`, `komrade_sessions_server` and `komrade_sessions_client`, which exist and grow | Factories, projects, workspaces and sessions on one machine, in HQ, the picker and the CLI. |
| B · Status and the Walkie Talkie | `komrade_agents`, `komrade_walkie_talkie`, `komrade_walkie_talkie_api`, `komrade_walkie_talkie_server`, `komrade_walkie_talkie_client`, `komrade_walkie_talkie_listening`, `komrade_walkie_talkie_conformance`, `komrade_hq_mail`, `komrade_hq_hotline` | Sessions say what they do, and mail each other and me. |
| C · The journal | `komrade_journal`, `komrade_journal_api`, `komrade_journal_server`, `komrade_journal_client`, `komrade_journal_files`, `komrade_journal_conformance`, `komrade_hq_journal` | What happened, live and kept. |
| D · Orchestration | `komrade_orchestration`, `komrade_orchestration_api`, `komrade_orchestration_server`, `komrade_orchestration_client`, `komrade_orchestration_conformance`, `komrade_hq_board`, and later `komrade_orchestration_linear` and `komrade_orchestration_github` | Tasks, dispatches and the board. |
| E · Komrades | `komrade_komrades`, `komrade_komrades_api`, `komrade_komrades_server`, `komrade_komrades_client`, `komrade_komrades_conformance`, `komrade_hq_komrades` | Personas that wake and work a board. |
| F · The fleet | `komrade_mesh_protocol`, `komrade_mesh`, `komrade_control_mesh`, `komrade_hq_fleet` | Hubs and work on other machines. |
| The review track | `komrade_review_conformance`, `komrade_review_forgejo` | Reviews, and a Forgejo. |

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
| `MergesFound` | The feed of a forge: what was merged from the branches that it was asked to look for. |
| `MergedAtAsked` | Another feature, through the host: whether a change was merged at the commit that is checked out. |
| `MergedFromAnswered` | The feed of a forge: what was merged from the branches that review asked after because someone waits, or that it gave no answer in time. |
| `FollowersChanged` | The control server: how many follow the inbox, with any choice of head. While the daemon keeps review current with nothing open, that counts as one. |
| `BringUpToDate`, `ForgeSwitched` | The daemon: ask every forge now, or ask one nothing from now on, or again. |
| `ChangeFollowersChanged` | The control server: how many follow one change. |
| `Fetched`, `FetchFailed` | Review's clones: the commits and the patches of one head, or why they are not there. |
| `MarksLoaded`, `KnownPullRequestsLoaded`, `DiffLoaded`, later `ReviewLogLoaded` | The stores: every root once at the start, and a diff or a review log when it is asked for. |
| `ContentArrived`, `ContentFailed` | The forge's part of the content of one pull request. |
| `SessionsChanged`, later | The event of the feature `sessions`, which the host routes: it reaches the inbox as rows, and review not at all, since a session names no branch. |
| An operation | A client, through the control plane. |

| Output | The edge does |
|---|---|
| `FeedWorks`, `FeedRests` | Tells the feed of one forge, by its host, to work or to rest: someone follows the inbox or nobody does, or I switched the forge on or off. |
| `LookAt` | Hands each feed the pull requests of its forge that someone has open. |
| `LookForMerges` | Hands the feed of a forge the branches that checkouts have at a commit that review knows no merge of. |
| `AskMergedFrom` | Asks the feed of one forge what was merged from some branches, and hands the answer back, or that there was none within a short time. |
| `AnswerMergedAt` | Answers the one who asked whether a commit was merged. |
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
  `read-file` is the exception: it is no input, and the server answers it from review's clones, because a commit never changes and review has nothing to decide about it.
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
- **It says what the inbox is for the head that a follower counts**, and the server publishes what changed in it.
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
| `RowSource`, of the inbox | The rows of one source, as a stream: the whole set and the moment it is as of, each time the source has something to say. It is told to work while someone follows the inbox, to rest while nobody does, and to read everything again on a refresh. A row with a branch says its head commit, the date of that commit and where git finds it, and a row says the moments its source knows of it. | The features `workspaces` and `sessions`, through the routing of the host. Until then: `komrade_daemon`, from the tree of the workspaces and the sessions of its machine. `komrade_review_memory`, from what it is told. |
| `PullRequestFeed` | Rest, or work. These pull requests are open on a review screen. Look for what was merged from these branches. What was merged from this one, asked at once and answered. What has this number in these repositories, which open pull requests and issues have these words in their titles, and the text of what has this number, each asked at once and answered. Ask now. The next delivery, the next merges, what it asked its forge and what that cost, or a failure. | The adapter of each forge: `komrade_review_github`, later `komrade_review_forgejo`. |
| `PullRequestContent` | The forge's part of the content of a pull request: its description, its checks and its timeline. | The adapter of each forge. |
| `Clones` | Fetch this head, from this address and this ref, with the branch it merges into, and say which commit it is compared with. The commits and the diff between this base and this head. How many commits this head holds that this commit does not. The whole of the file at this path, as this head has it. | `komrade_review_git`. `komrade_review_memory`, from the heads it is told to hold. |
| `PullRequestMerge`, later | Merge this pull request. | The adapter of a forge that can. An adapter may leave it out. |
| `ChangeMarksStore` | Load the marks of every change. Save the marks of this change. Remove them. | `komrade_archive_sqlite`. `komrade_review_memory`, for as long as it lives. |
| `DiffStore` | Load the diff of this state. Save this diff. Remove it. | `komrade_archive_sqlite`. |
| `KnownPullRequestsStore` | Load what every forge last said. Save what this one said. Remove it. | `komrade_archive_sqlite`. `komrade_review_memory`, for as long as it lives. |
| `KnownContentStore` | Load what a forge last said of this pull request. Save it. Remove it. | `komrade_archive_sqlite`. |
| `ReviewStore`, later | Load the review log of this change. Save it. Remove it. | `komrade_archive_sqlite`. |

`LocalChanges`, which step 7 built to read the git state of each worktree, is not in this table: step 10 of the first plan removed it.

- **A store works on an aggregate root, and on nothing inside one.**
  The last five are stores, and each loads, saves and removes whole roots of one [aggregate](../domains/reviewing.md#aggregates): the marks of a change, a kept diff, the known pull requests of a forge, the known content of a pull request, the review log of a change.
  A root may be as small as one value: the [key of the tokens](../domains/sessions.md#the-key-of-the-tokens) is a root of its own, which is made once, so `TokenKeyStore` has a `load` and a `save`, and no `remove`.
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

### The archive context

The archive was called the workspace, until that word came to name the [core unit](../domains/workspaces.md#workspace).
[Step A2](../plan.md#a2-names) renamed its crates to `komrade_archive` and `komrade_archive_sqlite`, with `ArchiveContext`, `SqliteArchive` and `archive.db`, as [Tom decided](../open-questions.md#by-tom-on-2026-12-11).
A daemon moves its database from `workspace.db` to `archive.db` once, when it opens the archive.

What komrade must not lose is kept in stores, and one context defines them all.
It follows the workspace context of gaslightmq.

| Part | Where | Says |
|---|---|---|
| A store contract | The sans-IO crate of the feature that needs it: `ChangeMarksStore`, `DiffStore`, `KnownPullRequestsStore`, `KnownContentStore` and `ReviewStore` in `komrade_review`. | What the feature asks of one store, and the errors of that. Each works on one [aggregate root](../domains/changes.md#aggregates): it loads, saves and removes whole roots. |
| The stores of one feature | The same crate: `ReviewStores`, one trait with an associated type for each store of review. | Everything review keeps. Review reaches its stores through it, and names no store. |
| The archive context | `komrade_archive`: `ArchiveContext`, one trait that requires the stores trait of every feature. | Everything a komrade keeps. A context that lacks a store does not compile. |
| An implementation | `komrade_archive_sqlite` for a database, `komrade_review_memory` for memory. | How a store keeps what it is handed. |
| The choice | The binary. | Which implementation is behind each store: `komrade daemon` opens `SqliteArchive`, the context over one database, and `komrade-dev` writes its own, `DevArchive`, over the stores in memory. A test takes the stores in memory as review's stores. |

- **A feature sees its own stores, and no other feature's.**
  `komrade_review_server` is handed the context as review's `ReviewStores`, and does not depend on `komrade_archive`.
  The factory will get the same context as its own stores trait, for its issues.
- **The context requires, and holds nothing.**
  gaslightmq's context has one set of stores, which it hands out.
  komrade's has the stores trait of each feature as a supertrait, because each feature takes the context as its own stores: `ArchiveContext: ReviewStores`, with no method of its own.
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
- **There is one archive context for all stores.**
  When factories come, their stores of issues and of counters become stores of `ArchiveContext`.
  `komrade-store-sqlite` is then folded into `komrade_archive_sqlite`: one crate, and one SQLite database for each daemon.
  Until then the two stand side by side, and neither depends on the other.
- **A daemon has one archive.**
  It holds what that daemon makes: my reviews and marks where I review, and the issues of the factories a daemon hosts.
  Nothing copies an archive to another daemon.
  Whether reviews should live next to the factory of their change instead is [open](../open-questions.md#where-reviews-live), and the answer changes which daemon keeps them, and no contract.

## The IO edge

The crates that do IO are async, and run on Tokio.

| Crate | The IO it does |
|---|---|
| `komrade_control_server` | HTTP and WebSocket, on the listener it is handed. |
| `komrade_control_client` | HTTP and WebSocket, over a Unix socket. |
| `komrade_review_server` | One task, its channels and the system clock. |
| `komrade_archive_sqlite` | One database file, and the copies of it. |
| `komrade_events` | None outside its process: the bus in memory awaits its own channels. |
| `komrade_review_client` | A timer for `read-item-text`, and nothing else of its own: it calls `komrade_control_client`. |
| `komrade_review_github` | GitHub through `komrade_github`. No timer. |
| `komrade_review_forgejo`, later | HTTP to a Forgejo, and the webhooks the daemon hands it. No timer. |
| `komrade_review_git` | Review's clones, and the fetches into them, through `komrade_git`. No timer. |
| `komrade_review_memory` | None outside its process: it awaits its own channels. |
| `komrade_github` | GitHub. How it reaches it is its own matter: today HTTP, with the token that the `gh` process hands out. |
| `komrade_hq_theme` | None outside its process: it names gpui. |
| `komrade_hq_inbox`, `komrade_hq_change` and `komrade_hq_terminal`, with their feature `ui` | None outside their process: they draw with gpui. |
| `komrade_hq` | The window, the keys, timers, and files of its own. |

- **The edge waits, and a sans-IO crate decides.**
  A task in the edge waits for a channel, a stream or a process.
  Then it calls a state machine with what happened.
  That call never waits, so it runs inside the task.
- **GitHub and git are asked on the blocking pool.**
  `komrade_github` and `komrade_git` are blocking crates and stay so.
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
      pub fn commands(&self) -> Vec<Offer<InboxCommand>>;
      pub fn offers(&self, page: &Page) -> Vec<Offer<InboxCommand>>;
  }
  ```

  `commands` is what can be done now, from the table `COMMANDS` that also holds its keys, and `offers` is what else the palette lists of it.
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
  It also holds the words that every feature writes its keys in, so a feature holds its own table of commands, and the root asks each in turn what a key runs where the keys are.
  The palette is there too, over offers that it does not know the makers of: the root joins them, and runs the command that the palette hands back.
- **The look is shared, and it is no feature.**
  `komrade_hq_theme` holds the tokens, the icons and the small elements of the mockup, so no view names another to look the same.

`Hq` is what the window drives.

| Input | Comes from | Goes to |
|---|---|---|
| A command | A key, a click or an entry of the palette. | The feature whose command it is. |
| A message of review | The live stream. | The shell, which notes that the stream is live, and the inbox. |
| A message of the fleet | Its live stream. | The shell, which notes that the stream is live, and the switch of factories, which tells the inbox which projects to list. |
| A message of the layouts | Their live stream. | The shell, which draws the tabs as they say. |
| A message of a change | The stream of the change that the selected row names. The fixtures, without a daemon. | The change, and the shell when it is the change that the window looks at: it notes that the stream is live. |
| The stream of a change did not open, or it ended | The task that follows it. | The shell, when it is the change that the window looks at. |
| An answer or an error | An operation that the app sent. `refresh` answers nothing that the state decides on. | The feature that asked: a change of a layout to the shell, an adoption to the inbox. |
| The stream did not open, or it ended | The task that follows the stream. | The shell. |
| The window opened, or came to the front | The window. | The shell. |

| Effect | The app does |
|---|---|
| Refresh | Sends `refresh` through `komrade_review_client`. |
| Follow the stream | Opens the stream of the inbox for the head that "Unread counts" names, with a wait between two tries until it opens, and says each try that failed. The shell asks again when an open stream ends, and when that option changes: the app then lets go of the stream it has. |
| Follow the sessions, the fleet, or the layouts | Opens the live stream of that feature in the same way. |
| Change a layout | Sends `place-tab`, `close-tab` or `share-split` through `komrade_workspaces_client`, and hands the state what came of it. |
| Look at a change, or at none | Lets go of the stream of the change it followed, which ends it, and follows the one of this change through `komrade_review_client`, with the same choice of head, trying as for the inbox. A change that review does not know is not tried again. |
| Mark a change read | Sends `mark-read` with the commit of the head it follows the change with, or of the one head the change has. |
| Store the settings, the recently opened or what I left in front | Writes the file. |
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
crates/
├── kibernetika_apimachinery/
├── kibernetika_controller_runtime/
├── komrade-*/                        # the hyphenated crates that leave, until they go
├── komrade_agents/
├── komrade_archive/
│   ├── komrade_archive/
│   └── komrade_archive_sqlite/
├── komrade_control/
│   ├── komrade_control_api/
│   ├── komrade_control_server/
│   ├── komrade_control_client/
│   └── komrade_control_mesh/
├── komrade_dirs/
├── komrade_events/
├── komrade_fleet/
│   ├── komrade_fleet/
│   ├── komrade_fleet_api/
│   ├── komrade_fleet_server/
│   ├── komrade_fleet_client/
│   ├── komrade_fleet_conformance/
│   ├── komrade_mesh_protocol/
│   └── komrade_mesh/
├── komrade_git/
├── komrade_github/
├── komrade_daemon/
├── komrade_hq/
│   ├── komrade_hq_shell/
│   ├── komrade_hq_inbox/
│   ├── komrade_hq_terminal/
│   ├── komrade_hq_change/
│   ├── komrade_hq_start/
│   ├── komrade_hq_mail/
│   ├── komrade_hq_hotline/
│   ├── komrade_hq_board/
│   ├── komrade_hq_komrades/
│   ├── komrade_hq_journal/
│   ├── komrade_hq_fleet/
│   └── komrade_hq_theme/
├── komrade_journal/
│   ├── komrade_journal/
│   ├── komrade_journal_api/
│   ├── komrade_journal_server/
│   ├── komrade_journal_client/
│   ├── komrade_journal_files/
│   └── komrade_journal_conformance/
├── komrade_kernel/
├── komrade_komrades/                 # the same five as the Walkie Talkie, without the listening
├── komrade_logging/
├── komrade_orchestration/            # the same five, and an adapter for each tracker
├── komrade_picker/
├── komrade_pty/
├── komrade_review/
│   ├── komrade_review/
│   ├── komrade_review_inbox/
│   ├── komrade_review_diff/
│   ├── komrade_review_api/
│   ├── komrade_review_server/
│   ├── komrade_review_client/
│   ├── komrade_review_git/
│   ├── komrade_review_github/
│   ├── komrade_review_memory/
│   └── komrade_review_conformance/
├── komrade_sessions/
│   ├── komrade_session/
│   ├── komrade_session_files/
│   ├── komrade_session_conformance/
│   ├── komrade_machine/
│   ├── komrade_sessions_api/
│   ├── komrade_sessions_server/
│   └── komrade_sessions_client/
├── komrade_tmux/
├── komrade_walkie_talkie/
│   ├── komrade_walkie_talkie/
│   ├── komrade_walkie_talkie_api/
│   ├── komrade_walkie_talkie_server/
│   ├── komrade_walkie_talkie_client/
│   ├── komrade_walkie_talkie_listening/
│   └── komrade_walkie_talkie_conformance/
└── komrade_workspaces/
    ├── komrade_workspaces/
    ├── komrade_workspaces_api/
    ├── komrade_workspaces_server/
    ├── komrade_workspaces_client/
    ├── komrade_workspaces_git/
    └── komrade_workspaces_conformance/
komrade/                              # the CLI and the daemon
komrade_dev/
komrade_menubar/
komrade_hq/                           # the desktop app
xtask/
```

A group is a directory that holds crates and is no crate itself.
The Cargo workspace lists the hyphenated crates by one glob that only their names match, `"crates/komrade-*"`, the crates of `kibernetika` by `"crates/kibernetika_*"`, each crate directly in `crates/` by its directory, and each group by its own.
`workspace-rules` fails when a directory under `crates/`, or a directory of a group below it, holds a `Cargo.toml` and is no member of the workspace, so a forgotten glob is caught instead of leaving a crate that nothing builds.
