# AGENTS.md

What an agent needs in every session, and cannot see from the code.
The design is in [`docs/specs/`](docs/specs/README.md), and a spec or a guideline that concerns your work is binding.

**This file stays small: a new crate gets its row in the file of [its group](docs/specs/architecture/crates.md#the-groups) and a `//!` of its own, and nothing here.**
What a feature does goes into the spec of its domain, and what a later change would break without knowing goes into a comment at the code.

## Commands

```bash
cargo build
cargo test -p komrade_session            # the tests of one crate
cargo test -p komrade_session rename     # those with "rename" in their name
cargo clippy -p komrade_session --all-targets
cargo fmt
cargo xtask                              # the rules that the compiler cannot see: docs/specs/guidelines/checks.md
cargo xtask sans-io                      # one of them; `cargo xtask --list` names them all
just hq-checks                           # on macOS: lint and test HQ with its views, which build there alone
just hq-needed "$(git merge-base origin/main HEAD)"    # whether CI runs its macOS job for what your branch changes
just hq-screenshot /tmp/hq.png --fixtures --keys j j   # on macOS: draw the window of HQ into an image
```

The toolchain is in `rust-toolchain.toml`: Rust 1.100.1, edition 2024.

## What you must not start

- **`komrade hq`, `just hq`, and `komrade_hq` without both `--screenshot` and `--fixtures`.**
  Without the first it opens a real window on the screen of the user.
  Without the second it is drawn over the real daemon: its keys act on real workspaces and sessions.
- **`komrade agent` and `komrade hook`**, from a script, a test or a session of yours.
  The first becomes a real agent, and the second reports for the session that its environment names.
- **`komrade daemon`, `just run`, `just install`, `just deploy`, `cargo install` and `komrade menubar install`.**
  They work on the real sessions, or replace what the user and the agents that run now use.
  The next daemon then brings the real archive to a version that no older build opens.
  `just dev` is a daemon over made-up parts in memory: next to a real one it needs `--listen`.
- **Any other command of your build, to try it out**, unless `KOMRADE_SOCKET` names a daemon that you started: it reaches the one of the user.
  The socket makes none of the commands above safe.
  What a skill of komrade tells you to run, such as `komrade radio`, is not meant here.
- **`tmux` on the default server**: the sessions of the user live there.
  A test starts a server of its own, as `crates/komrade_tmux/tests/server.rs` does.

## How the code is cut

- **Logic is sans-IO.**
  It lives in crates without sockets, files, processes, threads, clocks, randomness or async code: `handle(input, now) -> Vec<Output>`, with the time and every ID handed in.
  New logic goes there, and never into an adapter, a server, the CLI or a view.
- **The edge is thin.**
  An adapter does the IO that a core asks for, and decides nothing that one could want to test.
- **Features never name each other.**
  What one tells the others is an event, a closed enum in its sans-IO crate, and the composition root routes it: `komrade_daemon` for the daemon, `komrade_hq` for the app.
- **A client reaches komrade through the control plane alone**, by an operation or a live stream of a feature.
  What travels is a type of the feature's `_api` crate, and never one of its core.
- **A feature is the same crates each time**: the core, `_api`, `_server`, `_client`, and `_conformance` for its stores, which review does not have yet.
  Its server is handed its parts as one trait, such as `ReviewContext`, which the daemon, `komrade-dev` and the tests each fill.

| Group, below `crates/` | What it is about |
|---|---|
| [`komrade_control`](docs/specs/architecture/crates/control.md) | The control plane: operations, live streams, who asks. |
| [`komrade_fleet`](docs/specs/architecture/crates/fleet.md) | Machines, factories and projects. |
| [`komrade_workspaces`](docs/specs/architecture/crates/workspaces.md) | Workspaces, their worktrees, and how their tabs are laid out. |
| [`komrade_sessions`, `komrade_agents`](docs/specs/architecture/crates/sessions.md) | Terminals in tmux, and what the agents in them do. |
| [`komrade_walkie_talkie`](docs/specs/architecture/crates/walkie-talkie.md) | Mail between sessions, workspaces and the user: `komrade radio`. |
| [`komrade_journal`](docs/specs/architecture/crates/journal.md) | What happened, with who did it. |
| [`komrade_review`](docs/specs/architecture/crates/review.md) | Changes, the inbox, diffs and forges. |
| [`komrade_archive`](docs/specs/architecture/crates/archive.md) | The stores of the daemon, in one SQLite database. |
| [`komrade_hq`](docs/specs/architecture/crates/hq.md) | The desktop app: a crate for each feature of it. |
| [Applications](docs/specs/architecture/crates/applications.md) | The binaries at the top level, `komrade_daemon` and `komrade_picker`. |
| [Shared](docs/specs/architecture/crates/shared.md) | Names, git, GitHub, tmux, the event bus and the directories. |

The crates with a hyphen in their name [leave](docs/specs/architecture/crates.md#leaves), and nothing new builds on them.
An entry of `[projects]` in the user's configuration is no project of the fleet: it is older, and the code calls it a configured project.

## Where to read on

| You are about to | Read |
|---|---|
| Learn the words | [The glossary](docs/specs/domains/README.md#glossary) |
| Find out what is built, and what comes next | [The plan](docs/specs/plan.md#what-is-built) |
| Change what a feature does | The spec of its [domain](docs/specs/domains/README.md), then the file of its group |
| Write or change a core | [Sans-IO](docs/specs/guidelines/sans-io.md) |
| Add a crate, or a dependency on one | [The crate layout](docs/specs/architecture/crates.md) |
| Add an operation, a stream or a type that travels | [The control plane](docs/specs/architecture/control-plane.md) |
| Have a feature react to another one | [Events](docs/specs/architecture/events.md) |
| Write an error type | [Errors](docs/specs/guidelines/errors.md) |
| Keep something on disk | [The archive context](docs/specs/architecture/crates/archive.md#the-archive-context), and [the version of the archive](docs/specs/domains/reviewing.md#the-version-of-the-archive) |
| Change a command of the CLI | [The CLI](docs/specs/cli.md) |
| Change what an agent is told, or its hooks | [Agents, hooks and status](docs/specs/architecture/agents.md) |
| Change HQ | [HQ](docs/specs/domains/hq.md) |
| Decide what no spec decides | [Open questions](docs/specs/open-questions.md) |

## Rules

### Errors

Plain `thiserror` types, as [the guideline](docs/specs/guidelines/errors.md) says. `cargo xtask` holds what a machine can read of it.

- A value object has its own error, `BranchName` and `BranchNameError`.
  A crate has its own errors at its boundary, with a variant for each case that the caller decides on.
- Every field has a name.
  What a library or the system said is text in a field `reason`, an error of a crate of the workspace is in a field `error`, and the message writes either once.
- No `#[from]`, no `#[source]`, no `source()`, no `#[non_exhaustive]`, no `dyn Error`, and no `From` from the error of a library: a `map_err` at the call makes the crate's own error.
- `exn` stays inside the older crates that use it, a list in `xtask/src/let_off.rs` that only shrinks.

### Code

- An enum names the situation, and no `bool` parameter switches it.
- A closed enum is matched without `_`, so a new variant does not compile until somebody decides what it means.
- A type of its own for whatever has a name or a grammar, and no bare `String`.
- A method of the domain, and no leaked internals: `session.is_stale()`, and not `check_stale()`.
- A trait is named after what it can do or holds: `SessionMatch`, `SessionStore`.
- What someone may want to tune is a property of a configuration, with a name and a default.
- The CLI hands in the current directory and the environment, and no core reads them.
- No `Debug`, no error and no log repeats a token, or what somebody wrote in a prompt, in mail or in a pull request.
- A comment says a why that the code does not show.

### Tests

- Unit tests are in `mod tests` at the end of the file, integration tests in the `tests/` of the crate.
- A core is tested with plain calls, its inputs and the time as values: no runtime, no sleep and no clock.
- A store passes the check of its feature's `_conformance` crate where it has one, the store in memory and the one in SQLite alike. Review has none yet.
- Tests fix the JSON of what travels and of what the archive keeps.
- The name of a test is a sentence that says what holds: `a_crate_with_two_rows_fails`.

### Documents

- In Markdown, one sentence for each line.
- A spec says how it is meant to be, and [the plan](docs/specs/plan.md) what of it is built: a change that builds something changes both.
