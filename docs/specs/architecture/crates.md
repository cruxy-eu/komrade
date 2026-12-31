# Crate layout

komrade is cut into small crates, as gaslightmq is: vocabulary, logic, the IO edge and applications.
Each crate holds one district of the [town plan](../townplan/README.md), or one side of a contract between two.
This document has the rules between the crates.
Every crate has one row, in the file of [its group](#the-groups): what it holds, whether it does IO, and what it depends on.
A row says what the crate holds today, and what the target adds to it.
A row of a crate that does not exist yet is a plan, and [the plan](../plan.md) says in which step it comes.

## The groups

| Group | Holds |
|---|---|
| [The control plane](crates/control.md) | The types that every feature shares, the server that a feature is mounted on, and the client. |
| [The fleet](crates/fleet.md) | The machines, the factories and the projects, and the mesh between machines. |
| [Workspaces](crates/workspaces.md) | The workspaces of each project, their worktrees, and how their tabs are laid out. |
| [Sessions](crates/sessions.md) | The terminals of one machine, the agents in them, and what each agent does. |
| [The Walkie Talkie](crates/walkie-talkie.md) | The mail between sessions, workspaces and me. |
| [Questions](crates/questions.md) | What agents ask of me, and what I answer. |
| [Orchestration](crates/orchestration.md) | Missions, tasks, dispatches and gates. |
| [Komrades](crates/komrades.md) | The personas that persist, and what wakes them. |
| [The journal](crates/journal.md) | What happened, with who did it. |
| [Review](crates/review.md) | The changes, the inbox, the diffs and the forges. |
| [The archive](crates/archive.md) | Where a daemon keeps what it must not lose. |
| [HQ](crates/hq.md) | The desktop app: a crate for each feature of it, and the binary. |
| [The applications](crates/applications.md) | The binaries, the daemon that hosts the features, and the picker. |
| [The shared crates](crates/shared.md) | The names that every group uses, git, GitHub, tmux, the event bus and the directories. |

A new crate gets its row in the file of its group and a `//!` of its own, and nothing in this document or in `AGENTS.md`.
[The `dependencies` check](../guidelines/checks.md) reads the rows of every file, and fails for a crate that has none or two, or one in this document.

## Names

A crate is named with underscores, never hyphens, and its name starts with `komrade_`, or with `kibernetika_` for the Kubernetes-like crates.
`komrade`, the binary of the CLI, carries the name of the product alone.
The name in `Cargo.toml`, the directory and the path in code are then one string, so one search finds all three.
One crate has another name in code: the root `Cargo.toml` names `komrade_ddd` `ddd`, so that a mark reads `#[ddd::aggregate]`.
The crates of one group share a directory, and every directory carries the full name of its crate: `crates/komrade_review/komrade_review_api` holds `komrade_review_api`.
A crate of a group whose name does not start with the group's, as `komrade_machine` of `komrade_sessions`, says so in its `Cargo.toml`, with `group = "komrade_sessions"` under `[package.metadata.komrade]`, and lives in that group's directory. Only `komrade_sessions` and `komrade_fleet` hold such crates, and a crate whose name belongs to another group declares none.

The 11 crates that [leave](#leaves) keep the hyphenated names of before this rule, and their place, until they go.
No new crate gets such a name: the [`crate-names` check](../guidelines/checks.md) knows those 11 by a list, and the list can only shrink.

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
  A feature never depends on another feature, and [the `boundaries` check](../guidelines/checks.md) holds that.
  An `_api` that only puts operations of other features together may name their `_api`s, as `komrade_start_api` does.
  It holds a request, an answer and an error, and no state, no event and no rule.
  Only the daemon and its clients depend on it, and no feature names it.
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

## The checks

`cargo xtask` holds the crates to the rules that a machine can decide.
What each check fails on, which crates it lets off and when CI runs the macOS job is in [the checks](../guidelines/checks.md).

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
| `ui` | The view of a state, drawn with gpui or with ratatui. | Each [feature of the app](crates/hq.md#the-app-is-features-and-a-root), and `komrade_picker`. |
| `memory` | The stores and contracts of a core in memory, whose async methods have a body. For tests and for `komrade-dev`. | The core of each feature that declares a store. |

A trait of a sans-IO crate may declare an async method, because a declaration runs nothing.
A core declares its contracts that way.
Nothing else in sans-IO code names a future, and no sans-IO code has an async block.

A value that says a time, such as `updated_at`, is data and may be anywhere.
Asking the system what time it is happens at the edge alone.

### Domain crates

A domain crate holds the rules of a feature: its core, and what the core is made of.
It says so in its `Cargo.toml`, with the name of the feature without `komrade_`:

```toml
[package.metadata.komrade]
domain = "sessions"
```

`komrade_agents` lives beside `crates/komrade_sessions/`, and this line makes it a crate of the sessions.

It names the domain crates of its own domain, `komrade_kernel`, `komrade_text`, `kibernetika_apimachinery` and `komrade_ddd`, and no other crate of the workspace.
It does not name `komrade_control_api`, although that is vocabulary too: a core does not know how it is asked, and its `_server` turns an operation into an input.

The directory of each feature holds at least one domain crate, and the `_server` of the feature names its core or what stands on it: every domain crate that no other one of the feature depends on, which for review is the inbox.
An `_api` and a `_client` name none, and HQ no other than [the layers](#layers) say.
The [`boundaries` check](../guidelines/checks.md) holds all of that.
The daemon, the archive and the binaries but HQ may name any domain crate, and an adapter those of its feature.

An [aggregate root](../domains/changes.md#aggregates) is marked `#[ddd::aggregate]`, and does not compile with a field that is `pub`.
So no other crate writes its fields, and none makes one by writing them down.
[`komrade_ddd`](crates/shared.md) says what else the mark refuses, and what it does not see.
The [`marked-roots` check](../guidelines/checks.md) holds that what a store saves is marked.

### Test-support crates

A test-support crate is for the tests of other crates, and never ships: only a dev-dependency names it.
A `_conformance` crate holds what every implementation of a contract does, above all of a store, as one check.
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
  V["Vocabulary<br/>komrade_kernel · komrade_text · komrade_ddd · kibernetika_apimachinery · komrade_control_api"]
  L["Logic<br/>the core of each group · komrade_agents · komrade_archive"]
  A["Feature APIs<br/>every _api"]
  S["App state<br/>komrade_hq_shell · each feature of the app · komrade_picker"]
  IO["IO edge<br/>every _server, _client and _conformance · every adapter<br/>komrade_machine · komrade_git · komrade_github · komrade_tmux"]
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
Of the logic, the app state names the domain crates `komrade_agents` and `komrade_review_diff`, and `komrade_walkie_talkie_listening`, alone.
The view of a feature of the app is in the crate of that feature, behind its feature `ui`: with it, the crate is part of the IO edge.

## The IO edge

The crates that do IO are async, and run on Tokio.

- **The edge waits, and a sans-IO crate decides.**
  A task in the edge waits for a channel, a stream or a process.
  Then it calls a state machine with what happened.
  That call never waits, so it runs inside the task.
- **Git is asked on the blocking pool.**
  `komrade_git` is a blocking crate and stays so.
  An adapter that calls it does so on Tokio's blocking pool, and never on the task that owns a core.
- **Whoever waits for a store holds up no thread.**
  That is a duty of every store, whichever its contract: one that blocks does so on threads of its own, and nobody who waits for it has to know.
  A read of the archive blocks its thread, and a disk can be slow, so its stores do each read and each whole save as one job on the blocking pool.
  A daemon that stops waits for a job that has begun.
- **The edge exists once.**
  A sans-IO crate has no blocking or async side, so it needs no second variant.

## The Cargo workspace

The libraries live under `crates/`, the binaries and `xtask/` at the top level.

A group is a directory that holds crates and is no crate itself.
The Cargo workspace lists the hyphenated crates by one glob that only their names match, `"crates/komrade-*"`, the crates of `kibernetika` by `"crates/kibernetika_*"`, each crate directly in `crates/` by its directory, and each group by its own.
`workspace-rules` fails when a directory under `crates/`, or a directory of a group below it, holds a `Cargo.toml` and is no member of the workspace, so a forgotten glob is caught instead of leaving a crate that nothing builds.

## Leaves

The hyphenated crates that the target does not keep.
They keep their names until the plan removes them, in the step named.

| Crate | Goes to | Step |
|---|---|---|
| `komrade-api-spec`, `komrade-api-server` | The control plane. Since [A6](../plan.md#a6-the-clients) nothing is there but the health, and the issues and the workflow of the old factory, and `komrade-api-client` is gone. `GET /api/health` stays, in `komrade_daemon`. | [D6](../plan.md#d6-the-old-factory-leaves) |
| `komrade-net`, `komrade-protocol` | `komrade_mesh`, `komrade_mesh_protocol`. | [F1](../plan.md#f1-one-trust-list) |
| `komrade-factory`, `komrade-orchestrator`, `komrade-issue`, `komrade-workflow`, `komrade-counter`, `komrade-agent`, `komrade-store-sqlite` | `komrade_orchestration` and `komrade_komrades`: issues and workflows are redone as tasks and dispatches, and agent definitions are gone. | [D6](../plan.md#d6-the-old-factory-leaves) |
