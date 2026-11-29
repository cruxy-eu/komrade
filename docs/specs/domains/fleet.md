# Fleet

The fleet is every machine I run sessions on, with the sessions and worktrees on each.
It exists today for one machine, and `komrade machine pair|add` already connects more.

Review needs little of it: where my branches are checked out.
This document describes the concepts of the fleet, and what has to hold for them once sessions run on several machines.
How they run is in [sessions, machines and the mesh](../architecture/fleet.md).

## Machine

A machine is a computer that runs a komrade daemon: a laptop, a desktop, a rented server.

| Field | Meaning | Example |
|---|---|---|
| Name | What I call it, in `komrade machine add <name> <ticket>`. A daemon knows its own machine by its host name. | `devbox` |
| ID | The public key of its daemon. | `ab12…` |
| Outbound | My daemon added it, so my daemon reaches it. | |
| Inbound | It added my daemon, so it may connect to mine. | |
| Reachable | Whether it answered when it was last asked. | |

A name is how every other district names a machine.
The ID stays inside the mesh.

## Mesh

The mesh is the machines that reach each other, over iroh.
Reaching goes one way: the machine that adds another one reaches it.

- **Daemons speak to daemons over the mesh, and to nothing else there.**
  What they say is `komrade-protocol`, and `komrade-net` moves it.
- **A daemon without a relay is local.**
  It has no key and joins no mesh, and its fleet is its own machine.

The **home** of the desktop app is the daemon of the machine the app runs on.
The app talks to its home alone, over the [control plane](../architecture/control-plane.md).
Its home reaches the other machines for it.

## Forge

A forge is a place where repositories live, with their pull requests: GitHub, or a Forgejo in a homelab.
Its identity is its host: `github.com`, `forgejo.home.lan`.

- **A repository's forge is detected from its remote.**
  The host of its `origin` remote says where it lives: `github.com/cruxy-eu/komrade` is on GitHub because its remote says so.
  Nobody says it per repository, and nothing about a forge is in a repository's `.komrade.toml`.
- **A forge has a kind**, which says how it is spoken to: GitHub, Forgejo.

| The host of the remote | The forge | Configured |
|---|---|---|
| `github.com` | GitHub, through `komrade-github`. | Nowhere. It is built in. |
| A host named in the global configuration | The kind that the configuration says, such as a Forgejo on the home network. | Once, by host, with its kind and its token: `[review.forges."<host>"]` in `~/.config/komrade/config.toml`. |
| Any other host | None. The repository works from git alone. | Nowhere. |

- **A machine can have several forges**, and a fleet can too.
  Each repository is asked at its own.
- **A forge is never needed.**
  It is a source that adds what it knows, and a forge on the home network is reached without the internet.
- **A host without a forge is only a name.**
  Its repositories have checkouts and [changes](changes.md#change), read from git, and no pull requests.

The fleet only reads the host.
What a forge can do, and how it is asked, is a matter of [review](changes.md#forges).

## Repository

A repository is a project's code on a [forge](#forge), the same from every machine.
Its identity is the host, the owner and the name: `github.com/cruxy-eu/komrade`, `forgejo.home.lan/tom/notes`.

- **It is read from the remote of a clone.**
  A worktree's repository is what the URL of its remote `origin` names, whether the URL is written for SSH or for HTTPS.
  Case does not matter, and neither does a `.git` at the end.
- **A path is never a repository.**
  `/Users/tom/git/cruxy/komrade` on the laptop and `/home/tom/src/komrade` on a devbox are two clones of one repository.
- **A clone without a remote has no repository.**
  Its worktrees are listed, and they are no [checkouts](changes.md#checkout).

The repository is the [shared kernel](../townplan/README.md#the-repository-is-the-shared-kernel) between the fleet and review.

## Worktree

A worktree is a directory on one machine with one branch of a repository checked out.
Its identity is its machine and its path.

| Field | Meaning |
|---|---|
| Machine | The machine it is on. |
| Path | Where it is on that machine. |
| Branch | What it has checked out. Absent when HEAD is detached. |
| Repository | The [repository](#repository) of its clone. Absent when the clone has no remote. |
| Project | The [project](#project) that holds it, when one does. |

The overview of a machine does not carry the repository of a worktree, and it stays that way.
The daemon reads the remote of each clone itself when it fills review's checkouts.
The report of a machine to another daemon will carry it.

## Session

A session is a tmux session that works in a worktree, with the prompt it was started with.
Its identity is its `SessionId`, which is given when it is made and is the same on every machine.
Only its machine knows whether it is alive.

| State | Meaning |
|---|---|
| Live | Its tmux session runs. |
| Down | Its tmux session is gone, and its worktree is there. |
| Stale | Its worktree is gone. |

A session knows the branch it was started on, so it counts as a [checkout](changes.md#checkout) of that branch even when it is stale.

Later a session is also something I declare: see [declared state](#declared-state).

## Declared state

*Target.*
What runs where is declared once for the whole fleet, and each machine makes its part true.
How that works is in [the declared fleet](../architecture/fleet-model.md); these are its concepts.

| Concept | Meaning |
|---|---|
| **Resource** | Something I declare: a machine, a session, a factory. |
| **Spec** | What I want of a resource. I write it, through the CLI or HQ, from any machine. |
| **Status** | What is. Only the machine that runs the thing writes it. |
| **Declared state** | Every resource of the fleet, with its spec and its status. Every daemon keeps a copy. |
| **Placement** | Where a session runs: a machine I name, or anywhere. A factory names its machine, and its sessions are placed there. |
| **Binding** | The machine a session ended up on. It is decided once, and a session does not move. |
| **Suspended** | A session whose worktree is there and whose tmux session is not, because I said so. Resuming starts it again in the same worktree. |
| **Reconciling** | What a daemon does all the time: compare what is declared for its machine with what is there, and act. |
| **Adopting** | A daemon declaring, for me, a session that I started by hand on its machine. |

- **Nothing about the fleet is in a file on a machine.**
  A machine's own configuration says what is about that machine alone: its relay, its directories, the projects whose worktrees the picker lists.
- **A declared session and a session on its machine are two things.**
  The first is what I want, and the second is the worktree and the tmux session that a daemon makes from it.
  A session started by hand has the second at once, and gets the first when its machine adopts it.
- **tmux in a real worktree is what runs**, on every machine.

## Project

A project is a set of directories on one machine, under a name I chose: `[projects.<name>]` in the configuration of that machine, with `paths` and `aliases`.
A worktree in such a directory is called by the project's name and its path below it: `cruxy/komrade/control-api`, `gmq/main`.

- **A project is local to its machine.**
  Two machines can name the same repository differently, or not at all.
- **A project is not a repository.**
  One project can hold clones of several repositories, and one repository can have clones in two projects.

The session picker groups by project.
The inbox groups by repository, and borrows the project's name: see [groups](changes.md#groups).

## Fleet view

The fleet view is what a daemon knows about its whole fleet at one moment: every machine, each with its worktrees and its sessions.

```mermaid
flowchart LR
  subgraph home["Home daemon"]
    FV["Fleet view"]
  end
  own["Own machine<br/>registry · worktrees · tmux"] --> FV
  dev["devbox<br/>its status, over the mesh"] -.->|later| FV
  FV -->|checkouts, as events| RV["Review"]
  FV -.->|live stream, later| APP["HQ"]
```

- **Every machine speaks for itself.**
  A machine is the source of truth for its own sessions and worktrees.
  Later it says so as the status of the [declared state](#declared-state), which every daemon has a copy of.
- **The view holds the last that each machine said**, and whether the machine answers.
  A machine that stops answering keeps what it last said, marked as old.
- **The view says what my checkouts are, as an event.**
  Each worktree with a branch and a repository is a checkout, and so is each session.
  When they change, the fleet states `CheckoutsChanged`, and the daemon [routes it](../architecture/events.md) to review.

Today a daemon knows one machine, its own.
Its [overview](../architecture/fleet.md#worktrees-projects-and-the-overview), `GET /api/overview`, serves that to the session picker, and stays exactly as it is.
The fleet view comes next to it, as a feature on the control plane with a live stream, [later](../architecture/control-plane.md#sessions-later).
Other machines come with [the fleet's own work](../architecture/fleet.md#what-is-still-to-build).

## Aggregates

The fleet's aggregates exist in code today, and this design changes none of them.
Their stores are older than the [workspace](reviewing.md#the-workspace) and are not part of its context: each machine keeps its own, in files.
They already keep to the rule that [a store works on a whole root](changes.md#aggregates).

### Session

| | |
|---|---|
| **Root** | `Session`, in `komrade-session`. |
| **Identifier** | Its `SessionId`. |
| **Entities** | None. |
| **Value objects** | The path of its worktree, its branch, its prompt, when it was made, the branch and the worktree it was started from, the name of its tmux session (`PtyName`), and its owner. |
| **Store** | `SessionStore`, the port in `komrade-session`: save a session, get one, list them, find them by a loose query, remove one. `Registry` keeps one file for each session in the data directory of its machine. |

Invariants:

- A session has one worktree and one branch, which it names from the moment it is made.
- A session with an owner is the only live session of that owner.
- Whether it is live, down or stale is not kept: its machine works that out from tmux and the file system.

### Machine

| | |
|---|---|
| **Root** | The machines a daemon knows, in `komrade-net`: `Machines`. |
| **Identifier** | The daemon that holds them. There is one. |
| **Entities** | A machine entry, identified by its `MachineName`. |
| **Value objects** | `MachineName`, `MachineId`, and whether the entry is outbound, inbound or both. |
| **Store** | `Machines` itself reads and writes `machines.toml`, whole. |

Invariants:

- A name is there once, and so is a machine ID.
- A daemon is not in its own list.

### Resource

*Target.*

| | |
|---|---|
| **Root** | A resource of the [declared state](#declared-state): a `Machine`, a `Session` or a `Factory`. |
| **Identifier** | Its kind and its name: a `MachineName`, a `SessionId`, the name of a factory. |
| **Entities** | None. |
| **Value objects** | Its spec, its status, and its `ObjectMeta`: when its deletion was asked for, and who still has to clean up. A spec names a `Repository`, a `BranchName`, a `MachineName`. |
| **Store** | A store of the [workspace](reviewing.md#the-workspace), for the declared state: load every root, save one root, drop one root. |

Invariants:

- A spec is written by me, or by the factory that owns the session.
  A status is written by the machine that runs the thing, and by nobody else.
- A session that is bound to a machine stays bound to it.
- A session that a factory owns is placed on the machine that the factory names.
- A resource whose deletion was asked for goes only when nobody is left to clean up.

### What is no aggregate

| Thing | Why |
|---|---|
| Worktree | It is found, not kept: git and the file system are where it lives. |
| Project, forge | They are definitions, in the configuration. |
| Repository | It is a value object: two repositories with the same host, owner and name are the same. |
| Overview, fleet view | They are live state, worked out again when asked. |

## Decided and open

Decided:

- Sessions and worktrees come from the daemon.
- A daemon manages the fleet of sessions, and nothing else.
- A session, its worktree and its pull request may be on different machines.
- Later, sessions and factories are declared once for the fleet, a factory names its machine, and my own sessions can be placed on any machine.
- tmux in a real worktree stays what runs.
- The session picker, the overview behind it and the menu bar item are not changed.

Open:

- [What opening a session from the app does.](../open-questions.md#opening-a-session-from-the-app)
