# komrade design specs

komrade runs agent sessions in tmux, in git worktrees, on any number of machines.
It gets a native desktop app, komrade HQ, for reviewing the pull requests those sessions open: it lists the pull requests of my sessions and everything stacked on them, keeps that list current by itself, and opens a pull request on its diff at once.
A session that has no pull request yet is listed too, with the diff of its checkout.

These specs describe the design of both: the sessions and the fleet, which exist, and the PR review app, which is the next thing to build.
They are reference material: read them in any order and jump between them.
Except where a document says that something is built, they describe where the system is heading, not how the current code works.
The decisions the PR review app starts from are in the epic, [cruxy-eu/komrade#98](https://github.com/cruxy-eu/komrade/issues/98).

The conventions for code are in [`AGENTS.md`](../../AGENTS.md).

## Contents

| Document | What it covers |
|---|---|
| [`townplan/`](townplan/README.md) | The districts of komrade, what each one owns and how they depend on each other. |
| [`domains/`](domains/README.md) | The concepts in each district: pull requests, stacks, local changes, the inbox, marks, sessions, worktrees, machines, projects and the state of the app. |
| [`architecture/`](architecture/README.md) | The target runtime: the daemon, sessions in tmux and the mesh, where each part runs in a fleet, the control plane and the crate layout. |
| [`plan.md`](plan.md) | The build plan: ordered steps that each land as one pull request. |
| [`open-questions.md`](open-questions.md) | Decisions that are still open, each with a recommendation, and the ones that were settled. |

## The idea in one paragraph

A **Session** is a tmux session that works in a **Worktree**, on a **Machine** of my **Fleet**, and a **Daemon** on every machine manages them.
A **Pull request** lives in a **Repository** on a **Forge**, GitHub or a Forgejo, and a **Stack** is a tree of pull requests that build on each other.
A **Checkout** is a branch that a worktree somewhere in my fleet has checked out, with the session that works in it.
A **Local change** is the work on a checkout that has no pull request yet, read from the checkout through git.
The **Inbox** lists the pull requests of my checkouts, every pull request stacked on them and my local changes, per repository, as trees.
A **Mark** remembers what I read and what I reviewed, so a pull request is unread when it moved on and a diff shows only what is new.
A **Review** is what I write about one: comments, threads and a verdict.
The review of a pull request goes to its forge, and a **Local review**, of a local change, stays with me.
**Review** holds all of this as one state machine without IO.
An adapter for each forge hands it the pull requests through a **Feed**, and nothing else knows how they arrive.
The daemon hosts the **Control plane** and mounts review on it as a **Feature**.
**HQ**, the desktop app, follows the feature's **Live stream** and sends it **Operations**, and talks to nothing else.

## Design principles

- **Logic is sans-IO.**
  What komrade decides from here on lives in crates without sockets, files, processes, clocks or async code.
  A thin edge of adapter crates does the IO and calls them.
  See [the crate layout](architecture/crates.md#principles).
- **The daemon hosts, a feature decides.**
  The daemon manages the fleet of sessions.
  It mounts review on its control plane and owns none of its logic.
- **A pull request belongs to its forge, not to a machine.**
  A session, its worktree and its pull request may be on three different computers.
  They are joined by repository and branch, never by a path.
- **A diff is a diff.**
  A pull request's diff comes from its forge, and the diff of a checkout without a pull request comes from git.
  Everything that shows or compares a diff takes either.
- **A machine is the truth for its own sessions.**
  Only a machine knows whether its tmux session is alive, and nothing is copied between machines but its report.
- **State, not differences.**
  Every message of a live stream says what something is now.
  Applying one twice changes nothing, and a client that falls behind gets the whole state again.
- **Review names no forge.**
  It speaks to GitHub and to Forgejo through the same contracts, and a repository's forge follows from its remote.
- **A local review stays local.**
  What I write about a checkout without a pull request never goes to a forge, also not once it has a pull request.
- **Nothing asks a forge while nobody looks.**
  A feed runs while someone follows the stream of its feature.
- **One way in.**
  The desktop app reaches komrade only through the control plane.
  It never asks a forge, reads a session file or opens a socket to another machine.
- **What works is left alone.**
  The session picker, the overview behind it and the menu bar item stay exactly as they are.
  The PR review app is built next to them.
- **A restart loses nothing that matters.**
  Everything of review but the marks and my reviews is read from the forges again.
- **The keyboard comes first.**
  Every panel, every action and every pull request is one key or one search away.

## First version

The specs describe the target.
The first version of the PR review app that is used for real leaves these parts out:

| Left out | Instead |
|---|---|
| Sessions on other machines | The fleet is one machine. Review does not change when more arrive: see [the fleet](architecture/README.md#the-fleet). |
| Local changes of other machines | The diff of a checkout is read on the machine of the app. See [the fleet](architecture/README.md#the-fleet). |
| Forgejo | GitHub is the one forge. See [forges](domains/pull-requests.md#forges). |
| Webhooks | GitHub's feed polls. See [the feed](domains/pull-requests.md#the-feed). |
| Writing to a forge | Reviews of local changes are written and kept. A review of a pull request is sent in [a later step](plan.md). |
| The fleet view on the control plane | The daemon fills review's checkouts from the worktrees and sessions it already knows. See [sessions, later](architecture/control-plane.md#sessions-later). |
| Pull requests from forks | A pull request is found by a branch of its own repository. See [open questions](open-questions.md#pull-requests-from-forks). |

## What the design leaves out

### Dropped

Two crates have no place in this design, and [the plan](plan.md#5-remove-the-dropped-crates) removes them:

- `komrade-console`, the web console.
  The desktop app is the UI.
- `komrade-tmux-layout`, the KDL layouts for tmux.
  Nothing applies a layout any more.

### Future: the agent software factory

komrade is meant to grow into an agent software factory: boards of issues that place work on machines and move it through the phases of a workflow.
The crates for it stay in the repository and are not part of this design: `komrade-factory`, `komrade-orchestrator`, `komrade-agent`, `komrade-issue`, `komrade-workflow`, `komrade-store-sqlite`, `komrade-counter`, `kibernetika-apimachinery` and `kibernetika-controller-runtime`.
Nothing here builds on them.
The daemon still wires them in today (`komrade start`, `--orchestrator`, `/api/issues`), and this design leaves that as it is.

## Related material

- [`pr-review-v2.html`](pr-review-v2.html): the chosen design of the app, as interactive mockups, with the command palette on its last tab.
  Open the file in a browser.
- [`pr-review-v1.html`](pr-review-v1.html): the first version of the mockups, kept as reference.
- [`architecture/diagram.html`](architecture/diagram.html): an interactive diagram of one pull request on its way to the screen, the fleet and the crates.
  Open the file in a browser.
- [`../session-pick.md`](../session-pick.md): the session picker, whose grouping, keys and search the inbox follows.
