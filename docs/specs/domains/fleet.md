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
- **A forge that cannot be reached leaves what it said.**
  Review keeps it, and a forge on the home network is reached without the internet.
- **A host without a forge is only a name.**
  Its repositories have no pull requests, so they have no [changes](changes.md#change).

The fleet only reads the host.
What a forge can do, and how it is asked, is a matter of [review](changes.md#forges).

## Repository

A repository is a project's code on a [forge](#forge), the same from every machine.
Its identity is the host, the owner and the name: `github.com/cruxy-eu/komrade`, `forgejo.home.lan/tom/notes`.

- **It is read from the remote of a clone.**
  A worktree's repository is what the URL of its remote `origin` names, whether the URL is written for SSH or for HTTPS.
  Case does not matter, and neither does a `.git` at the end.
  The user and the port in the URL do not either, so an SSH and an HTTPS remote of one repository name the same one.
- **The owner is everything between the host and the name.**
  A forge with nested groups gives an owner of several segments: `gitlab.com/acme/tools/widgets` is owned by `acme/tools`.
- **A path is never a repository.**
  `/Users/tom/git/cruxy/komrade` on the laptop and `/home/tom/src/komrade` on a devbox are two clones of one repository.
- **A clone without a remote has no repository.**
  Its worktrees are listed, and its sessions name no [change](changes.md#change).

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
The report of a machine to another daemon will carry it.

## Session

A session is a tmux session that works in a worktree, with the prompt it was started with.
Its identity is its machine and its `SessionId`.
Only its machine knows whether it is alive.

| State | Meaning |
|---|---|
| Live | Its tmux session runs. |
| Down | Its tmux session is gone, and its worktree is there. |
| Stale | Its worktree is gone. |

A session knows the branch it was started on, so the fleet can say which change it works on: the [pull request](changes.md#pull-request) of that branch, in its repository.

## Project

A project is a set of directories on one machine, under a name I chose: `[projects.<name>]` in the configuration of that machine, with `paths` and `aliases`.
A worktree in such a directory is called by the project's name and its path below it: `cruxy/komrade/control-api`, `gmq/main`.

- **The name and the aliases are the project's.**
  A directory has no name of its own: it is called by its project's name, or by one of its aliases, and what a `*` matched.
- **A project is local to its machine.**
  Two machines can name the same repository differently, or not at all.
- **A project is not a repository.**
  One project can hold clones of several repositories, and one repository can have clones in two projects.

The session picker groups by project.
The inbox groups by repository, and borrows the project's name: see [groups](changes.md#groups).

## Fleet view

The fleet view is what a daemon knows about its whole fleet at one moment: its own machine and every machine it added, each with its projects, its worktrees and its sessions.

```mermaid
flowchart LR
  subgraph home["Home daemon"]
    FV["Fleet view"]
  end
  own["Own machine<br/>registry · worktrees · tmux"] --> FV
  dev["devbox<br/>over the mesh"] -.->|later| FV
  FV -.->|which session works on which branch, later| RV["Review"]
  FV -.->|live stream, later| APP["HQ"]
```

- **Every machine reports for itself.**
  A machine is the source of truth for its own sessions and worktrees, and nothing is copied between machines but that report.
- **The view is a merge of reports.**
  It holds the last report of each machine, and whether the machine is reachable.
  A machine that stops answering keeps its last report, marked as old.
- **The view says which session works on which branch, as an event, later.**
  The daemon [routes it](../architecture/events.md) to review, which shows the session next to the change of that branch.
  Review needs nothing else from the fleet, and nothing at all in its first milestone: it is built from pull requests.

Today a daemon knows one machine, its own.
Its [overview](../architecture/fleet.md#worktrees-projects-and-the-overview), `GET /api/overview`, serves that to the session picker, and stays exactly as it is.
The fleet view comes next to it, as a feature on the control plane with a live stream, [later](../architecture/control-plane.md#sessions-later).
Reports from other machines come with [the fleet's own work](../architecture/fleet.md#what-is-still-to-build).

## Aggregates

The fleet's aggregates exist in code today, and this design changes none of them.
Their stores are older than the [workspace](reviewing.md#the-workspace) and are not part of its context: each machine keeps its own, in files.
They already keep to the rule that [a store works on a whole root](changes.md#aggregates).

### Session

| | |
|---|---|
| **Root** | `Session`, in `komrade-session`. |
| **Identifier** | Its `SessionId`, on its machine. Across the fleet: its machine and its `SessionId`. |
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
- Later, sessions and factories are declared once for the fleet, a factory names its machine, and my own sessions can be placed on any machine: [a sketch](../architecture/fleet.md#the-declared-fleet-a-sketch).
- tmux in a real worktree stays what runs.
- The session picker, the overview behind it and the menu bar item are not changed.

Open:

- [What opening a session from the app does.](../open-questions.md#opening-a-session-from-the-app)
