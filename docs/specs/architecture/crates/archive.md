# The crates of the archive

In `crates/komrade_archive/`.
See [the archive context](#the-archive-context).

| Crate | Holds | Depends on |
|---|---|---|
| `komrade_archive` | The [archive context](#the-archive-context): one trait that requires the stores trait of every feature that keeps something in a daemon's database: review, workspaces, the sessions, the Walkie Talkie, the questions, the journal and the fleet, and in the target orchestration and Komrades. It holds no store, no logic and no implementation: it is the one place that says what a komrade keeps. | `komrade_review`, `komrade_workspaces`, `komrade_session`, `komrade_walkie_talkie`, `komrade_questions`, `komrade_orchestration`, `komrade_komrades`, `komrade_journal`, `komrade_fleet` |
| `komrade_archive_sqlite` | The stores of a daemon in one SQLite database, `archive.db`, at the path it is handed. It implements the store contracts of each feature, one aggregate root at a time, and the tables of one feature know nothing of another's. Its `SqliteArchive` is the archive context over that database. It moves the database a daemon kept before the archive had its name, `workspace.db`, to `archive.db` once. It holds the steps from each [version of the archive](../../domains/reviewing.md#the-version-of-the-archive) to the next, and copies an archive before it takes one. With the step that gives it the sessions, and the one that gives it what the daemon polls, it takes over what it is handed of them, `FormerFiles`, and does not know where that was kept. It passes the conformance check of each feature in its tests. This crate does IO. | `komrade_agents`, `komrade_archive`, `komrade_review`, `komrade_review_diff`, `komrade_workspaces`, `komrade_session`, `komrade_walkie_talkie`, `komrade_questions`, `komrade_orchestration`, `komrade_komrades`, `komrade_journal`, `komrade_fleet`, `komrade_kernel` |

## The archive context

The archive was called the workspace, until that word came to name the [core unit](../../domains/workspaces.md#workspace).
[Step A2](../../plan.md#a2-names) renamed its crates to `komrade_archive` and `komrade_archive_sqlite`, with `ArchiveContext`, `SqliteArchive` and `archive.db`, as [Tom decided](../../open-questions.md#by-tom-on-2026-12-11).
A daemon moves its database from `workspace.db` to `archive.db` once, when it opens the archive.

What komrade must not lose is kept in stores, and one context defines them all.
It follows the workspace context of gaslightmq.

| Part | Where | Says |
|---|---|---|
| A store contract | The sans-IO crate of the feature that needs it: `ChangeMarksStore`, `KnownPullRequestsStore` and `ReviewStore` in `komrade_review`, and in the target `DiffStore` and `KnownContentStore`. | What the feature asks of one store, and the errors of that. Each works on one [aggregate root](../../domains/changes.md#aggregates): it loads, saves and removes whole roots. |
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
  Whether reviews should live next to the factory of their change instead is [open](../../open-questions.md#where-reviews-live), and the answer changes which daemon keeps them, and no contract.
