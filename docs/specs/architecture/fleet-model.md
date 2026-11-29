# The declared fleet

This document describes the fleet as it is meant to work: I say what should run and where, once, for all my machines, and each machine makes that true.
It is the target.
What exists today is in [sessions, machines and the mesh](fleet.md), and nothing here changes how a session started by hand works.

The model is Kubernetes in its shape, and tmux in its substance.

## What I want to say

- "This factory runs on this machine", and its sessions go there.
- "Start a session on the devbox", or "start a session somewhere", for my own work.
- "Suspend this one", and later "resume it".

I say it once, from any machine, and it holds for the fleet.
No machine has a file that says what the fleet should do.

## Resources

What I declare is a resource.
A resource has a **spec**, which says what I want, and a **status**, which says what is.

| Resource | Its spec says | Its status says |
|---|---|---|
| **Machine** | Its name, the key of its daemon, how many sessions it takes, and labels. | Whether it answers, since when, and how many sessions it runs. |
| **Session** | The repository, the branch or the prompt it starts from, what runs in it, [where it is placed](#placement), whether it is running or suspended, and who owns it: nobody, or a factory and its issue. | The machine it is bound to, its worktree there, its branch, and whether its tmux session is live, down or suspended. |
| **Factory** | Its name, the machine it runs on, and the repositories it works on. | Whether it runs, and how many sessions it has. |

- **A spec is written by me**, through the CLI or HQ, or by a factory for the sessions it starts.
- **A status is written by one machine**: the one that runs the thing.
  Nobody else writes it, so two machines never disagree about it.
- **Every resource carries the same bookkeeping**: when its deletion was asked for, and who still has to clean up before it may go.
  That is `ObjectMeta` of `kibernetika-apimachinery`, which exists.
- **A resource names things by what survives**: a machine by its name, a repository by its [`Repository`](identity.md#repository), a session by its `SessionId`.
  No spec holds a path.

### A session, declared and running

There are two things called a session, and they are one above the other.

| | Is | Lives |
|---|---|---|
| The **declared session** | What I want: a resource. | In the declared state of the fleet. |
| The **session on its machine** | What runs: a worktree and a tmux session, with its entry in the registry. It is today's `Session`. | On the machine it is bound to. |

The daemon of a machine makes the second from the first.

- **A session started by hand keeps working as it does.**
  `komrade session start` makes the worktree and the tmux session at once, on the machine I am at, and asks nobody.
  The daemon of that machine then declares it for me: a session placed on this machine, running.
  It is in the fleet like every other, and nothing about starting it changed.
- **The session picker reads what it reads today.**
  It lists the sessions and worktrees of its own machine, from the overview.

## Declaring

| I do | With |
|---|---|
| Add a machine to the fleet | `komrade machine add <name> <ticket>`, as today. It also declares the machine. |
| Say how much a machine takes | `komrade machine set <name> --capacity 4` |
| Start a session on a machine | `komrade session start --on <machine> "…"` |
| Start a session wherever there is room | `komrade session start --anywhere "…"` |
| Suspend and resume | `komrade session suspend <session>`, `komrade session resume <session>` |
| Declare a factory | `komrade factory create <name> --on <machine> --repository <remote>…` |
| All of the above, with keys | HQ, through the operations of the [sessions feature](control-plane.md#sessions-later) |

The CLI and HQ talk to the daemon of the machine I am at.
That daemon takes the declaration, keeps it, and spreads it.

## Where the declared state lives

It has to be there when any one machine is off: the laptop sleeps, a devbox is shut down, the machine of a factory restarts.

| Option | How | For | Against |
|---|---|---|---|
| **Replicated on every daemon** | Each daemon keeps all of it, and two daemons bring each other up to date over the mesh. | No machine is special, so any one can be off. It works on the home network with nothing else. I can declare from wherever I am. | Two copies can be changed while apart, so there must be a rule for that. |
| One machine that is always on | That machine holds it, and the others ask. | One writer, nothing to merge. | Nothing can be declared, and nobody can look, while that machine is off or out of reach. A fleet with one laptop and one devbox has no such machine. |
| A git repository of declarations | Declarations are files, and every daemon pulls. | History, diffs and review of every change, and text I can edit. | It needs a forge to spread, so it leans on what komrade must not lean on. It cannot hold status, which changes all the time, so a second place is needed anyway. |

**Recommendation: replicated on every daemon.**

The rule for two copies that changed while apart is small, because of how resources are shaped.

- **A spec has one writer in practice: me.**
  When I did change one resource on two machines while they could not reach each other, the later change holds, as a whole.
  A resource is small, and "the later one wins" is what I would expect.
- **A status has one writer by design**: the machine that runs the thing.
- **A deletion is not forgotten.**
  A deleted resource stays, marked, until whoever has to clean up has done so and every daemon that could have it has heard.

Each daemon keeps the declared state in its [workspace](../domains/reviewing.md#the-workspace), as one more store of the same context.
Two daemons exchange what the other lacks or has older, when one reaches the other and at an interval, over the connection that the reaching one opened.
The mesh is not changed for this: state spreads along the connections that exist, in both directions.

A git repository stays possible as a way in and out: declarations can be written to files and read from them, for a backup or to set up a fleet again.
It is not where they live.

## Reconciling

Every daemon runs a loop that compares what is declared for its machine with what is there, and acts to close the gap.

```mermaid
flowchart LR
  DS[("Declared state<br/>a copy on every daemon")] -->|what is placed on this machine| C["Controllers<br/>level-triggered"]
  C -->|clone · worktree · tmux session| M["This machine<br/>worktrees · tmux"]
  M -->|what is there| C
  C -->|status| DS
  DS <-->|the mesh| O["Other daemons"]
```

- **A pass reads state, and not what caused it.**
  It looks at every resource placed on its machine and at what runs, and takes one step for each.
  Running it again is always safe, so a missed change, a crash or a restart is put right by the next pass.
- **It runs at an interval, and sooner when nudged**: when a declaration arrives, and when something on the machine changes.
  That is `Controller`, `run` and `Nudge` of `kibernetika-controller-runtime`, which exist.
- **What a pass decides is a plain function**, from a resource and what is there to the next step.
  The loop around it waits and acts.

For one session placed on this machine:

| Declared | There is | The daemon |
|---|---|---|
| Running | No clone of its repository | Clones it, from its forge. |
| Running | A clone, no worktree | Makes the worktree, on the branch that the session names. |
| Running | A worktree, no tmux session | Starts the tmux session in it. |
| Running | A live tmux session | Nothing. It writes the status. |
| Suspended | A live tmux session | Ends the tmux session, and keeps the worktree. |
| Suspended | A worktree, no tmux session | Nothing. |
| Deleted | A tmux session or a worktree | Ends the session, and removes the worktree unless work would be lost. Then it says so in the status and waits for me. |
| Deleted | Nothing | Lets the resource go. |

For a factory placed on this machine, the daemon runs it: its orchestrator starts and suspends with the resource.
A factory declares the sessions it needs, placed on its own machine, and the same loop makes them.

## Placement

Placement answers "on which machine does this run".

- **A factory names its machine.**
  Every session it starts is placed there, and nowhere else.
- **A session of mine names a machine, or says "anywhere".**
- **"Anywhere" is decided once.**
  The daemon where I declared the session picks a machine: one that answers and has room, and of those one that has a clone of the repository already, and of those the one with the fewest sessions.
  It writes the machine into the session, and from there the session is placed like any other.
- **A session does not move.**
  Its worktree is on its machine, with work in it that may be in no commit.
  Running it elsewhere is a new session on the same branch.
- **A machine refuses what is beyond its capacity**, in the status of the session.
  The session waits, and I can place it elsewhere.

## tmux stays the runtime

A session is a tmux session in a real worktree, on a real machine, and I can attach to it.
That does not change.

| Not a goal | Why |
|---|---|
| Containers and sandboxes | A session works in a worktree I can open, with the tools of its machine. |
| A Kubernetes cluster | The fleet is a handful of my own machines. A daemon on each is all the control plane there is. |
| Moving a session between machines | Its worktree holds work. |
| Scaling by itself | I say what runs. |

Google's AX is the comparison: an orchestrator for agents that runs them in containers on Kubernetes.
komrade takes three of its ideas, and none of its runtime:

| Idea | In komrade |
|---|---|
| **Declared resources** | A session and a factory are resources with a spec and a status, and a loop makes the status follow the spec. |
| **Suspend and resume** | A suspended session has its worktree and no tmux session. Resuming starts a tmux session in the same worktree. |
| **Credentials that agents never see** | A credential is declared by reference and held by a daemon. What needs one is done by the daemon, and no session's environment holds a token. See [open questions](../open-questions.md#credentials-that-agents-never-see). |

## What follows for the rest

### Which factory owns a change

A declared session says who owns it: a factory and one of its issues, or nobody.
It also says its repository and its branch, which is a [change](../domains/changes.md#change).
So the declared state, which every daemon has, says which factory owns which change.
No machine has to claim anything.

### How a verdict reaches a factory

Review states a [verdict](events.md#verdicts) about a change.
The daemon I review on looks the change up in the declared state: its session, the factory that owns it, the machine of that factory.

| The factory is | The verdict |
|---|---|
| Nobody's: no session of the change has an owner | Goes nowhere. |
| On this machine | Is routed to it on the bus. |
| On another machine | Is handed to that machine over the mesh, with the review, until it confirms. See [verdicts on another machine](events.md#verdicts-on-another-machine). |

### Where reviews and issues live

| Thing | Lives in the workspace of |
|---|---|
| The declared state | Every daemon. |
| The issues of a factory | The daemon of the machine that the factory names. |
| My reviews and marks | The daemon I review on. |

A factory names its machine, so it is always clear where its issues are.
Whether my reviews should be copied to more machines is [open](../open-questions.md#where-reviews-live-with-several-factories).

### When a machine is off

| Off is | Then |
|---|---|
| A machine with sessions | Their status says since when it is unknown. The sessions are where they were when it comes back: tmux sessions that ended with a reboot are started again, because they are declared as running. |
| A machine that something new is placed on | The declaration waits in every other copy, and the machine makes it true when it is back. |
| The machine of a factory | The factory stands still. Reviews work, and verdicts wait to be handed over. |
| The machine I declared from | Nothing. Every other daemon it reached has what I declared. |
| The laptop with HQ | Nothing runs differently. HQ is a window on the fleet. |

### Without the internet

The relay of the mesh is on the home network, so machines at home reach each other with nothing outside.
Declared state, status, the diffs of worktrees and verdicts all travel on the mesh.
A session on another machine needs its repository there: a clone that exists, or a forge it can reach, which for a Forgejo at home is the home network.

## What this does not change

- A session started by hand, `komrade session pick`, the overview and the menu bar item work as they do.
- Trust is the allowlist of each daemon, made by pairing, and goes one way.
- Milestone 1 of [the plan](../plan.md#milestones) needs none of this.

## Decided and open

Decided:

- Factories and sessions are declared once for the fleet, and never in a file on a machine.
- A factory names its machine, and its sessions run there.
- My own sessions can be placed on a named machine, or anywhere.
- Every daemon reconciles what is placed on its machine, level-triggered.
- tmux in a real worktree stays the runtime.
  Containers, sandboxes and a Kubernetes cluster are no goals.

Open:

- [Where the declared state lives.](../open-questions.md#where-the-declared-state-lives)
- [How "anywhere" picks a machine.](../open-questions.md#how-anywhere-picks-a-machine)
- [Credentials that agents never see.](../open-questions.md#credentials-that-agents-never-see)
- [Whether forges are declared too.](../open-questions.md#whether-forges-are-declared-too)
