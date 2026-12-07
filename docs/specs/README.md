# komrade design specs

komrade runs agent sessions in tmux, in git worktrees, on any number of machines.
It gets a native desktop app, komrade HQ, to see what those sessions have changed and to review it.
HQ lists the pull requests that concern me, with their stacks, brings that list up to date when I look, and opens one on its diff at once.
An agent's work is in it from the draft pull request the agent opens when it starts.
It reads every diff from git, in a clone it keeps, so what was fetched works when the internet does not.

These specs describe the design of both: the sessions and the fleet, which exist, and HQ, which is the next thing to build.
They are reference material: read them in any order and jump between them.
Except where a document says that something is built, they describe where the system is heading, not how the current code works.
HQ started as the epic [cruxy-eu/komrade#98](https://github.com/cruxy-eu/komrade/issues/98), and [open questions](open-questions.md#settled) lists what was decided since.

The conventions for code are in [`AGENTS.md`](../../AGENTS.md).

## Contents

| Document | What it covers |
|---|---|
| [`townplan/`](townplan/README.md) | The districts of komrade, what each one owns and how they depend on each other. |
| [`domains/`](domains/README.md) | The concepts in each district, and the aggregates they form: changes, stacks, pull requests, the inbox, marks, reviews, sessions, worktrees, machines, forges, projects and the state of the app. |
| [`architecture/`](architecture/README.md) | The target runtime: the daemon, sessions in tmux and the mesh, where each part runs in a fleet, what works without the internet, the control plane, events, [where review gets its data](architecture/sources.md), what identifies each thing, and the crate layout. |
| [`guidelines/`](guidelines/README.md) | How the code is written where the design leaves a choice: [errors](guidelines/errors.md) first. |
| [`plan.md`](plan.md) | The build plan: milestones, and ordered steps that each land as one pull request. |
| [`open-questions.md`](open-questions.md) | Decisions that are still open, each with a recommendation, and the ones that were settled. |

## The idea in one paragraph

A **Session** is a tmux session that works in a **Worktree**, on a **Machine** of my **Fleet**, and a **Daemon** on every machine manages them.
A **Forge**, GitHub or a Forgejo, tells review of each **Pull request** that concerns me: one I opened, a draft of an agent among them, or one that asks for my review.
A **Change** is the work on one branch of a **Repository**, as its pull request shows it, and git says what is in it, in a clone that review keeps.
A **Stack** is a tree of changes that build on each other.
The **Inbox** lists the changes that concern me, per repository, as trees.
A **Mark** remembers what I read and what I saw, so a change is unread when it moved on and a diff shows only what is new.
A **Review** is what I write about a change: comments, threads and a verdict, kept by komrade and by nothing else.
**Review**, the feature, holds all of this as one state machine without IO.
Features tell each other what happened as **Events**, and the daemon routes them.
The daemon hosts the **Control plane** and mounts review on it as a **Feature**.
**HQ**, the desktop app, follows the feature's **Live streams**, the inbox and the change it has open, sends it **Operations**, and talks to nothing else.

## Design principles

- **Logic is sans-IO.**
  What komrade decides from here on lives in crates without sockets, files, processes, clocks or async code.
  A thin edge of adapter crates does the IO and calls them.
  See [the crate layout](architecture/crates.md#principles).
- **The inbox is generic, and a source maps its data into it.**
  It is groups of rows, each with a name, a title and whatever is attached to it, and a row needs nothing attached.
  Today's source states my sessions and worktrees under their projects, from what the daemon's overview knows already, and the pull requests of forges are attached to them.
  Nothing new scans, watches a file system or installs a git hook, and nothing reads a working tree.
  Review reads commits, in clones it keeps itself.
- **Streams inside, and work only while someone looks.**
  A feed hands review what changed, and the control plane streams it to HQ.
  A forge is asked about the inbox when I come to it, and about one pull request when I open its review screen: nothing polls, and nothing runs by the clock.
  See [where review gets its data](architecture/sources.md).
- **komrade works when a forge cannot be reached.**
  With GitHub down, the inbox shows what GitHub last said, as old, and every diff that was fetched, the marks and the reviews work.
  A Forgejo at home needs no internet.
- **komrade owns reviews.**
  Every review lives in komrade, anchored to commits, and none is posted to a forge.
  Agents now, and the factory later, act on komrade's reviews.
- **It works without the internet.**
  My machines and the network between them are enough, and the mesh needs nothing new for that.
- **One context defines what is kept.**
  Marks, reviews and what forges last said are stores of one workspace, and the composition root picks what is behind them: SQLite for now.
  See [without the internet](architecture/README.md#without-the-internet).
- **Features are decoupled, and react through events.**
  A feature says what happened, and the composition root wires who reacts.
  See [events](architecture/events.md).
- **The daemon hosts, a feature decides.**
  The daemon manages the fleet of sessions.
  It mounts review on its control plane and owns none of its logic.
- **A change belongs to its repository, not to a machine.**
  A session, its worktree and its pull request may be on three different computers.
  They are joined by repository and branch, never by a path.
- **A diff comes from git.**
  A forge says which commits a pull request holds, and git reads them in a clone that review keeps.
  No forge hands over a diff.
- **A machine is the truth for its own sessions.**
  Only a machine knows whether its tmux session is alive, and what is in its worktrees.
- **State, not differences.**
  Every message of a live stream says what something is now.
  Applying one twice changes nothing, and a client that falls behind gets the whole state again.
- **One way in.**
  The desktop app reaches komrade only through the control plane.
  It never runs git, asks a forge, reads a session file or opens a socket to another machine.
- **What works is left alone.**
  The session picker, the overview behind it and the menu bar item stay exactly as they are.
  HQ is built next to them.
- **The keyboard comes first.**
  Every panel, every action and every change is one key or one search away.

## What comes first

The specs describe the target.
[The plan](plan.md#milestones) reaches it in milestones, and the first one is only about seeing:

| Milestone | What it brings |
|---|---|
| 1. What my sessions changed | The inbox of my sessions and worktrees, each with its pull request and its stack, the diff of each from git, the overview, and what is new since my last look. |
| 2. Reviews | Comments, suggestions, threads and verdicts, kept by komrade, and handed to the session that wrote the code. |
| 3. The fleet | Sessions on other machines, and their diffs. |
| Later | Forgejo, which tells komrade what changes. |

## What the design leaves out

### Dropped

Two crates have no place in this design, and [the plan](plan.md#5-remove-the-dropped-crates) removes them:

- `komrade-console`, the web console.
  The desktop app is the UI.
- `komrade-tmux-layout`, the KDL layouts for tmux.
  Nothing applies a layout any more.

### Future: the agent software factory

komrade is meant to grow into agent software factories.
There can be several, each on one machine.
Issues are a factory's backlog, workflows and the orchestrator its production lines, agents its workers, and reviews its quality control.
The [town plan](townplan/README.md#the-factories-build-on-the-others-and-none-builds-on-them) has factories as a district, marked later, with their contracts to the others, and [factories](domains/factory.md) says what one is at that level.
The crates for it stay in the repository and are not part of this design: `komrade-factory`, `komrade-orchestrator`, `komrade-agent`, `komrade-issue`, `komrade-workflow`, `komrade-store-sqlite` and `komrade-counter`.
The two kibernetika crates are not among them: they are for the fleet's controllers, one reconcile loop for each daemon, as [the sketch of the declared fleet](architecture/fleet.md#the-declared-fleet-a-sketch) has it.
Nothing here builds on them, and reviews work without a factory.
The daemon still wires them in today (`komrade start`, `--orchestrator`, `/api/issues`), and this design leaves that as it is.
One thing is prepared for them: a factory will act on komrade's own [reviews](domains/reviewing.md#reviews) of its changes, which it will hear of as [verdict events](architecture/events.md#verdicts).

## Related material

- [`pr-review-v2.html`](pr-review-v2.html): the chosen design of the app, as interactive mockups, with the command palette on its last tab.
  Open the file in a browser.
- [`pr-review-v1.html`](pr-review-v1.html): the first version of the mockups, kept as reference.
- [`review-data-flow.html`](review-data-flow.html): how the review screen gets its data, as a map of the parts, a sequence for each moment, and the choices Tom made on it.
  Open the file in a browser.
- [`changes-and-items.html`](changes-and-items.html): review and the inbox taken apart, the two heads of a change, every event of review, and the order of the list, with the choices Tom approved on 2026-12-07.
  Open the file in a browser.
- [`architecture/diagram.html`](architecture/diagram.html): an interactive diagram of one change on its way to the screen, the fleet and the crates.
  Open the file in a browser.
- [`../session-pick.md`](../session-pick.md): the session picker, whose grouping, keys and search the inbox follows.
