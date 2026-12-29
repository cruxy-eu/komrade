# komrade design specs

komrade runs coding agents in tmux, in git worktrees, on my own machines, and gives me one place to oversee them: komrade HQ.
A piece of work is a workspace, with the terminals and the agents that work in it.
Agents write to each other and to me, hand each other tasks, and a few of them, the Komrades, persist and wake by themselves.
I read what they changed, from git, and say what I think of it, in komrade and nowhere else.

These specs describe the design of that.
They are reference material: read them in any order and jump between them.
Except where a document says that something is built, they describe where the system is heading, not how the current code works.
The conventions for code are in [`AGENTS.md`](../../AGENTS.md).

## Contents

| Document | What it covers |
|---|---|
| [`features.md`](features.md) | What komrade does, feature by feature, in the words of whoever uses it. |
| [`townplan/`](townplan/README.md) | The districts of komrade, what each one owns and how they depend on each other. |
| [`domains/`](domains/README.md) | The concepts of each district and the aggregates they form, with a glossary. |
| [`architecture/`](architecture/README.md) | The target runtime: the daemon and its roles, tmux, the mesh, agents and their hooks, addresses, the control plane, events, identity and the crate layout. |
| [`cli.md`](cli.md) | The commands of the `komrade` CLI. |
| [`guidelines/`](guidelines/README.md) | How the code is written where the design leaves a choice: [sans-IO](guidelines/sans-io.md), [errors](guidelines/errors.md) and [the checks](guidelines/checks.md). |
| [`plan.md`](plan.md) | The build plan: six phases and the review track, in steps that each land as one pull request. |
| [`open-questions.md`](open-questions.md) | What is still open, each with a recommendation, and what was settled. |
| [`architecture/diagram.html`](architecture/diagram.html) | The target on one page: the model, where state lives, the components, six interactions, the crates and the build order. Open it in a browser. |
| [`hq-main-screen.html`](hq-main-screen.html) | The design of HQ's main screen, to click through. Open it in a browser. |
| [`hotline-and-briefing.html`](hotline-and-briefing.html) | The design of the two screens on which I answer what waits for me, to click through. Open it in a browser. |

## The idea in one paragraph

A **Fleet** is my machines, and a **Daemon** runs on each.
A **Factory** has **Projects** and the **Komrades** that work on them, and its state lives on one machine, its **Hub**.
A **Project** has a directory and one or more **Repositories**.
A **Workspace** is one directory on one machine for one piece of work, with a **Worktree** of each repository of its project that it touches.
A **Session** is a terminal, kept alive by tmux, in a workspace, in the home of a Komrade or in a plain directory, and an **Agent** is what may run in it.
An **Address** names a session, a workspace, a Komrade or me, and names no machine.
The **Walkie Talkie** carries mail between addresses, and a **Safehouse** is a thread of it.
A **Mission** groups **Tasks**, a **Dispatch** is one attempt at a task by a worker in a workspace of its own, and a **Gate** waits for me.
A factory's **Board** is its tasks.
A **Komrade** is a persona that persists: it has a home and a memory, wakes on mail, a schedule or an event, and can work a board.
A **Change** is the work on one branch, a **Stack** is a tree of changes, and a **Review** is what I write about a change.
The **Journal** keeps what happened, with who did it.
Each of these is a **Feature** on the **Control plane**, a state machine without IO that tells the others what happened as **Events**.
**HQ**, the picker, the CLI and the menu bar item follow **Live streams** and send **Operations**, and talk to nothing else.

## Design principles

- **The workspace is the core unit.**
  It is what the inbox lists, where most sessions live and what an address is built on.
  It exists with or without sessions.
- **A session is a terminal, and an agent is what may run in it.**
  tmux keeps a session alive, with my shell in it.
  An agent comes and goes, and a session with none is a terminal of my own.
- **Machines are abstracted away.**
  I ask for work, not for a machine.
  No name, no address and no row of the inbox says where something runs, unless I ask to see it.
- **Every piece of state has one writer.**
  A factory's hub writes the state of the factory and of its projects.
  A machine writes what runs on it.
  A Komrade's home writes the Komrade.
  Only the fleet directory is copied and settled, and it is small.
- **Logic is sans-IO.**
  What komrade decides lives in crates without sockets, files, processes, clocks or async code, and `cargo xtask` holds them to it.
  A thin edge of adapter crates does the IO and calls them.
  See [the sans-IO guideline](guidelines/sans-io.md) and [the crate layout](architecture/crates.md#principles).
- **Features are decoupled, and react through events.**
  A feature says what happened, and the composition root wires who reacts.
  No feature names another.
  See [events](architecture/events.md).
- **One way in.**
  Every client reaches komrade through the control plane: HQ, the picker, the CLI, the menu bar item, an agent's hook, and another daemon.
- **State, not differences.**
  Every message of a live stream says what something is now.
  Applying one twice changes nothing, and a client that falls behind gets the whole state again.
- **Mail is kept before it is delivered.**
  A message, a task and a dispatch survive a busy agent and a machine that is off.
- **A factory runs by itself only when I say so.**
  Orchestration does nothing until someone uses it, and a board is worked by nobody or by a Komrade of that factory.
- **komrade owns reviews, and tasks.**
  Every review lives in komrade, anchored to commits, and none is posted to a forge.
  A task is komrade's own, and may link to an issue of a tracker.
- **It works without the internet.**
  My machines and the network between them are enough.
  A forge and a tracker are optional sources, each behind its own adapter, and what one last said is kept and shown with its age.
- **Work happens only while someone looks, and nothing runs by the clock.**
  A forge is asked when I come to the inbox or open a change.
  Everything else is told.
- **tmux in a real worktree is the runtime.**
  No containers, no sandboxes and no cluster.
  komrade takes Kubernetes' model, a spec, a status and a reconcile loop, and none of its runtime.
- **The keyboard comes first.**
  Every panel, every action and every change is one key or one search away.

## Where komrade comes from

komrade started as a CLI that made a worktree and a tmux session for a prompt.
Its specs then described HQ as an app to review what sessions changed.
This design widens it to where I work with agents.

## What comes first

[The plan](plan.md#phases) builds the target in six phases, one machine first:

| Phase | What it brings |
|---|---|
| A. The model | Factories with their projects, workspaces and sessions, in HQ with a terminal, in the picker and in the CLI. |
| B. Status and the Walkie Talkie | What each agent is doing, and mail between agents and me. |
| C. The journal | What happened, kept. |
| D. Orchestration | Tasks, dispatches and the board. |
| E. Komrades | Personas that wake and work a board. |
| F. The fleet | Hubs and work on other machines. |
| The review track | Read marks, what is new, reviews, merging, Forgejo: next to all of it. |

## Related material

- [`hq-v3.html`](hq-v3.html): the mockup before the main screen, which still shows the places of HQ: the board, the Komrades, the journal, the mail and the fleet.
- [`pr-review-v2.html`](pr-review-v2.html): the mockup of the review screens, for what is inside the tab Changes.
- [`hq-tiles.html`](hq-tiles.html): the first mockup of a workspace as a card in the sidebar.
- [`review-data-flow.html`](review-data-flow.html): how the review screen gets its data, moment by moment.
- [`changes-and-items.html`](changes-and-items.html): review and the inbox taken apart, the heads of a change, read and unread, every event of review, and the order of the list, with the choices I made on 2026-12-07.
- [`../session-pick.md`](../session-pick.md): the session picker as it is today, whose grouping, keys and search the inbox follows.
