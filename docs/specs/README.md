# komrade design specs: the PR review app

komrade gets a native desktop app for reviewing pull requests.
It lists the pull requests of my sessions and everything stacked on them, keeps that list current by itself, and opens a pull request on its diff at once.

These specs describe the target design.
They are reference material: read them in any order and jump between them.
They describe where the system is heading, not how the current code works.
The decisions they start from are in the epic, [cruxy-eu/komrade#98](https://github.com/cruxy-eu/komrade/issues/98).

## Contents

| Document | What it covers |
|---|---|
| [`townplan/`](townplan/README.md) | The districts of komrade, what each one owns and how they depend on each other. |
| [`domains/`](domains/README.md) | The concepts in each district: pull requests, stacks, the inbox, marks, sessions, worktrees, machines, projects and the state of the app. |
| [`architecture/`](architecture/README.md) | The target runtime: where each part runs in a fleet, the control plane and the crate layout. |
| [`plan.md`](plan.md) | The build plan: ordered steps that each land as one pull request. |
| [`open-questions.md`](open-questions.md) | Decisions that are still open, each with a recommendation, and the ones that were settled. |

## The idea in one paragraph

A **Pull request** lives in a **Repository** on GitHub, and a **Stack** is a tree of pull requests that build on each other.
A **Checkout** is a branch that a worktree somewhere in my **Fleet** has checked out, with the **Session** that works in it.
The **Inbox** lists the pull requests of my checkouts and every pull request stacked on them, per repository, as trees.
A **Mark** remembers what I read and what I reviewed, so a pull request is unread when it moved on and a diff shows only what is new.
**Review** holds all of this as one state machine without IO.
A **Feed** hands it the pull requests, by polling first and by webhooks later, and nothing else knows how they arrive.
The **Daemon** hosts the **Control plane** and mounts review on it as a **Feature**.
The **Desktop app** follows the feature's **Live stream** and sends it **Operations**, and talks to nothing else.

## Design principles

- **Logic is sans-IO.**
  What komrade decides lives in crates without sockets, files, processes, clocks or async code.
  A thin edge of adapter crates does the IO and calls them.
  See [the crate layout](architecture/crates.md#principles).
- **The daemon hosts, a feature decides.**
  The daemon manages the fleet of sessions.
  It mounts review on its control plane and owns none of its logic.
- **A pull request belongs to GitHub, not to a machine.**
  A session, its worktree and its pull request may be on three different computers.
  They are joined by repository and branch, never by a path.
- **State, not differences.**
  Every message of a live stream says what something is now.
  Applying one twice changes nothing, and a client that falls behind gets the whole state again.
- **Nothing asks GitHub while nobody looks.**
  A feed runs while someone follows the stream of its feature.
- **One way in.**
  The desktop app reaches komrade only through the control plane.
  It never runs `gh`, reads a session file or opens a socket to another machine.
- **A restart loses nothing that matters.**
  Everything but the marks is read from GitHub again.
- **The keyboard comes first.**
  Every panel, every action and every pull request is one key or one search away.

## First version

The specs describe the target.
The first version that is used for real leaves these parts out:

| Left out | Instead |
|---|---|
| Sessions on other machines | The fleet is one machine. Review does not change when more arrive: see [the fleet](architecture/README.md#the-fleet). |
| Webhooks | The feed polls `gh pr list` per repository. See [the feed](domains/pull-requests.md#the-feed). |
| Writing to GitHub | The app reads. Approving, commenting and merging come in [later steps](plan.md). |
| Sessions on the control plane | The daemon fills review's checkouts from the worktrees it already knows. `komrade session pick` and the CLI keep today's API until [the sessions feature](architecture/control-plane.md#sessions-later) replaces it. |
| Pull requests from forks | A pull request is found by a branch of its own repository. See [open questions](open-questions.md#pull-requests-from-forks). |

## Out of scope

The issue and factory crates (`komrade-issue`, `komrade-workflow`, `komrade-factory`, `komrade-orchestrator`, `komrade-store-sqlite`, `komrade-counter`), the kibernetika crates and `komrade-agent` are no part of this design: nothing here builds on them, and nothing here places them.

`komrade-console`, the web console, is deprecated.
It has no place in this design, and [the plan](plan.md#5-remove-komrade-console) removes it.

## Related material

- [`pr-review-v2.html`](pr-review-v2.html): the chosen design, as interactive mockups, with the command palette on its last tab.
  Open the file in a browser.
- [`pr-review-v1.html`](pr-review-v1.html): the first version of the mockups, kept as reference.
- [`architecture/diagram.html`](architecture/diagram.html): an interactive diagram of one pull request on its way to the screen, the fleet and the crates.
  Open the file in a browser.
- [`../architecture.md`](../architecture.md): the older target architecture of the whole of komrade.
  Where these specs say something else, [these specs hold](architecture/README.md#what-these-specs-replace).
- [`../session-pick.md`](../session-pick.md): the session picker, whose grouping, keys and search the inbox follows.
